# Features in detail

The README lists each cargo feature in one line. This page has the detail: what each feature adds and what a build without it does, the binary size work and the measurements behind performance claims (newest numbers go here, with the command that reproduces them).

## Cargo features

All on by default except `quotes`, `webview`, `collab` and `plugins`; `--no-default-features --features ui-egui,...` picks a subset. `scripts/check-features.sh` type-checks every feature alone and left out.

### `ui-egui`

the egui frontend (default; required, the only frontend)

### `typst`

`.typ` notes, Typst math, symbol panel, embedded Typst math font (`crates/typst-engine/assets/fonts/NewCMMath-Book.otf`, 1.4 MB; text and monospace faces come from the installed system fonts with Settings > Typst > "Use system fonts")

Symbols of a display formula in the preview select one by one: the math worker keeps each glyph's ink box and source range with the cached bitmap; a drag highlights the glyphs it covers (in source order) and copy gives their source (Typst: the typed text from the first to the last selected glyph; LaTeX: the characters shown, e.g. `α`); the whole formula still copies as `$$source$$`. Inline math and Live preview select the formula as a whole. Frame cost with 6 formulas on screen (perf `preview_perf::display_math_frames`, median of 3 runs): idle 0.14 -> 0.14 ms, drag-select 0.14 -> 0.17 ms, with a selection 0.14 -> 0.19 ms.

Draw a symbol tolerates tilted drawings: the recognizer tries the drawing at 0, ±12 and ±24 degrees (small penalty per degree) and aligns each template with its best angle (ADR `symrec-glyph-template-recognizer.md`). Simulated pen strokes from three query fonts (`crates/symrec/examples/eval.rs aliases=1`, release, mean of NotoSansMath, DejaVuMathTeXGyre, DejaVuSans; top-1 / top-5 %): rotated 5° 60.3 / 81.4 -> 63.4 / 85.3, 15° 32.0 / 48.0 -> 60.6 / 84.0, 25° 7.4 / 14.3 -> 56.0 / 79.0; usual distortion (±8°) 61.2 / 83.1 -> 63.3 / 85.5. Orientation pairs (→ ↑, ∪ ⊂, ≤ ≥, ∧ ∨, ⊥ ⊤, ...; the drawn one ranks above its partner): upright 213 -> 227 of 228, at 25° 58 -> 217 of 228. More angles mean more chances for a scribble to pass, so `min_score` went 0.46 -> 0.47: 46 of 60 seeded random scribbles still give no result (as upright-only at 0.46; 41 with rotations at 0.46; test `random_scribbles_are_rejected_as_often_as_without_rotations`). Recognition runs on the recognizer thread, 2.3 -> 3.0 ms per drawing on average (max 13 ms; the five cosine passes use an 8-lane dot product).

File > "Export..." (palette `file.export`, for `.typ` and `.md` notes; a Markdown note goes through the same Markdown-to-Typst conversion as the Typst preview engine) opens a window like Tinymist's export: PDF (standard None / PDF/A-1b..4 / PDF/UA-1, page range), PNG (one image per page, ppi), SVG (per page or merged), HTML (Typst's HTML target, compiled again on demand; normal compiles never build it), Markdown (converted from the HTML element tree; equations as SVG files in `<name>-assets/`) and plain text; Enter exports, Esc cancels, then the system save dialog. All run on the render worker from the last good compile (`Engine::export`). Release, 11 pages, embedded fonts: PDF 3-4.5 ms, PDF/A-2b 3.6 ms, PNG at 144 ppi 150 ms, SVG 10-14 ms, HTML 5.7 ms (0.5 ms cached), Markdown 6.5 ms, text 0.1 ms. No new crates: `typst-svg` and `typst-html` are already compiled into `typst`. Limits: [issues/typst-export-limits.md](issues/typst-export-limits.md).

Math renders are cropped to their ink, not to Typst's page: the math worker walks the frame (glyph boxes, shapes with their stroke, images, clipped groups) and grows the page before `typst_render` when anything reaches past it, so `#underline`, `#overline`, `#strike` and `#highlight` boxes (below or above the `bounds` text edges) are never cut, next to fractions and big operators or alone (`crates/typst-engine/src/math.rs` `ink_extent`; tests `tests/it/math_clip.rs`, which failed before: an underline alone at 14 pt and up was cut). One extra frame walk per formula on the math worker, not on the UI thread.

A formula that fails keeps its last render (`MathHold` in `crates/app-core/src/services.rs`, `MathRenderer::math_in_slot`): the slot is the formula's place (preview: note, block index and formula number in the block; Live: n-th display or inline formula of the tab) and held renders are kept per slot and look (size, colour, pixel ratio), at most 64 MiB of bitmaps (oldest dropped first), and used only when the old and new source share at least 3 bytes and half of the shorter one, so a formula never shows another formula's render; while a broken formula re-renders after a keystroke its held render and error stay (same geometry, no placeholder) (limits: [issues/ui-math-editor-limits.md](issues/ui-math-editor-limits.md)). The preview draws a red one-line error under a display formula (full message on hover) and a red `!` badge on an inline one; Live draws the badge on the rendered formula. Switching "Math syntax" drops all held renders.

Math highlighting in the editor: each `$...$` / `$$` section of a Markdown paragraph is split by a token pass, Typst math through `typst_syntax::parse_math` and the `.typ` tag map, LaTeX through a byte tokenizer (`crates/typst-engine/src/math_hl.rs`, `math_tokens`), colours from the theme roles (functions = link, symbols = tag, `^ _ & \\` = keyword, numbers, strings, comments, delimiters = marker). Tokens are cached per formula text (thread-local map, cleared at 4 096 formulas), so typing outside a formula tokenizes nothing and typing in one tokenizes only it (unit test `math_tokens_are_cached_per_formula`). Cost per formula (test profile): LaTeX 1.3 us for 68 bytes, Typst 9.9 us for 61 bytes. Keystroke frame typing inside a formula of a note with 300 formulas (`perf` test `math_note_typing_in_a_formula`, perf profile, three alternating runs each, machine load 10-12, key frame median): Source 0.66-0.69 ms without highlighting, 0.69-0.80 ms with it; Live 0.68-0.74 ms, 0.62-0.90 ms (within noise).

Math autocomplete (Settings > Editor > "Math autocomplete", default on): static tables built once on a background thread when a Markdown editor first has the keyboard (`crates/typst-engine/src/complete.rs`: 1 273 Typst names = codex symbols + 46 math functions with snippets; 879 LaTeX names = the converter's table + tex2typst-rs + 59 snippets; 2.5 ms; glyphs kept only when the embedded math font has them, checked there, not per frame), ranked on the UI thread (prefix matches by length, then `fuzzy_rank`, 50 items: 46-153 us per keystroke), model and tab-stop session in `crates/app-core/src/editor/math_complete.rs`, popup in `crates/ui-egui/src/editor/math_popup.rs` (virtualized rows). Same perf test with the popup opening on every second key: key frame median 0.74-0.91 ms (Source) and 0.83-1.23 ms (Live) against 0.69-0.80 / 0.62-0.90 ms with the setting off; max 1.5-2 ms (6.6 ms once) after moving the glyph check off the frame (before: 6-11 ms when the popup first opened, from `has_glyph` lookups). `.typ` notes: [plans/math-autocomplete.md](plans/math-autocomplete.md).

Without it: math stays source text

### `pdf`

Typst PDF export (needs `typst`; drops the krilla PDF stack)

Without it: no Export PDF command; the keymap entry says it is not built in

### `typst-packages`

`@preview/...` Typst packages downloaded over HTTPS (needs `typst`; drops ureq, native-tls and the libssl runtime dependency)

Without it: only packages already on disk (`@local`, the Typst cache) resolve; a missing `@preview` package is a diagnostic in the preview

### `mermaid`

` ```mermaid ` blocks as diagrams in the preview and in Live preview (Settings toggles; mermaid-rs-renderer; resvg is shared with `excalidraw`). Diagrams are shown `font size / 15` times their SVG size (fitted to the column).

Rendered diagrams are cached on disk (`<cache>/mermaid`, one file per diagram, theme, width and scale: labels + PNG, ~100 KB, the 400 newest kept), so a note opened again, also after a restart, skips the font load and the layout. Measured on an 8-node flowchart (perf profile): render 52 ms warm, 69 ms with the first font load (system fonts ~100 ms when not in the OS page cache), of which the layout is ~40 ms; a cache hit is 3.7 ms (read + PNG decode), the background write 4 ms.

Arrows: the renderer's edge paths (`EdgeLayout::points`) are kept with the labels (`DiagramText::edges`, also in the disk cache, format `iron-sheets-mermaid-3`) and matched to the source line that declares each edge by its node ids (`diagram::edge_lines`: `from`, an arrow token, then `to` on one line, `%%` comments skipped, the n-th equal edge to the n-th such line). In the preview a pointer within 6 px of an arrow (not over a node or label) highlights it with a hand cursor, a click sends `ScrollToLine` for its line, and the preview caret (`caret::Mark::Path`) is drawn along the arrow when the editor caret is on that line outside a label's text. Tests: `diagram::tests::*`, `mermaid_render::tests::edges_carry_their_ends_and_a_path_inside_the_diagram`, the cache round trip, kittest `mermaid_ux::edges_are_hoverable_clickable_and_carry_the_preview_caret` (screenshots `mermaid-edge-hover`, `mermaid-edge-caret`). Limits: [issues/uiegui-mermaid-edge-limits.md](issues/uiegui-mermaid-edge-limits.md).

Without it: a mermaid block is a plain code block (also in Live preview), no Settings rows for it

### `codehl`

syntax colours in fenced code blocks (syntect, two-face; Settings toggle; free when `typst` is on, which links the same syntax dump)

Without it: code blocks are plain text, no Settings row

Code files (any extension the tree shows that is not a note, image or PDF; else the `#!` line or the file name) are coloured in the source view with the same highlighter: the file is cut into blocks at top-level items after a blank line (at most 300 lines / 32 KB each), each block is one cached job keyed by its text, so an edit re-highlights only its block on the `codehl` worker while the old colours stay. Limits: [issues/uiegui-code-file-highlighting.md](issues/uiegui-code-file-highlighting.md). 250 KB `.rs` file, typing in the middle, perf profile, three runs, codehl off (= before: plain) -> on: key frame median 0.57 / 0.38 / 0.70 -> 0.86 / 1.11 / 0.95 ms (rerun after the review fixes: 0.31 / 0.72 / 0.82 -> 0.86 / 1.05 / 1.25 ms), next frame 0.28 / 0.29 / 0.36 -> 0.28 / 0.38 / 0.37 ms, first 3 frames after open 0.45 / 0.57 / 0.75 -> 0.50 / 0.47 / 0.47 ms. `cargo test -p iron-sheets --profile perf --test perf -- editor_perf::code_file_250kb_typing --nocapture --test-threads 1`.

### `font-lilex`

the embedded Lilex editor font

Without it: Hack

### `kanban`

Kanban boards (Settings toggle)

Without it: `kanban-plugin` notes are plain Markdown

### `git`

branch/dirty count in the status bar, tree badges, diff gutter, a Git panel (stage, unstage, discard, commit, push, pull, fetch, branches, remotes, init, stash, amend, file history; Settings toggle); a branch switch refused for local changes offers "Stash and switch"; repos inside other repos' untracked folders are listed too; unstaging a rename unstages both paths. No implicit writes: every git call carries `--no-optional-locks`, `GIT_OPTIONAL_LOCKS=0`, `-c gc.auto=0` and `-c maintenance.auto=false`; background calls are read-only (asserted per call with a logging git wrapper, and `.git/index` is byte-identical after scans of a stat-dirty tree); fetch, pull and push only on command; `git --version` once per git program on the worker, below 2.30 the panel shows a one-line hint (`docs/adr/appcore-git-hardening.md`)

Without it: no Git code and no `git` processes

### `calendar`

Calendar sidebar tab and daily notes (Settings toggle)

Daily note names use the Moment.js date tokens Obsidian uses: `YYYY YY Y`, `Q Qo`, `M MM Mo MMM MMMM`, `D DD Do`, `DDD DDDo DDDD` (day of year), `d do dd ddd dddd` and `e`/`E` (weekday), `W WW Wo` + `GGGG GG` (ISO week and its year), `w ww wo` + `gggg gg` + `e` (locale week); `[text]` is literal, every other letter stays as typed. A name that does not fix one day (year with month and day, or with day of year, or a week year with week and weekday) falls back to `YYYY-MM-DD`. Like Obsidian (Moment's locale follows the app language), names, ordinals and the locale week follow the app language, with Moment's own locale data: English `Sa`/`Sat`/`Saturday`, `7th`, weeks start Sunday and week 1 holds 1 January; German `Sa`/`Sa.`/`Samstag`, `7.`, `März`/`Okt.`, weeks start Monday and week 1 holds 4 January (ISO). Switching the app language therefore renames future daily notes whose format uses names or ordinals. No time tokens (a daily note has no time).

Without it: no calendar code

### `quotes`

a random quote at the bottom of the empty-tab page (laid out below the page's rows and recent notes, so a small window scrolls instead of overlapping) as `quote - author` (in a quotes file the last ` - `, ` — ` or ` -- ` on a line separates the author); the quotes file is read once on a worker thread (never on the UI thread) and each tab picks its quote from its own seed (`Tab::seed`, set at creation), so a tab keeps its quote and new tabs pick again; Settings rows "New-tab quotes" and "Quotes file" (off by default: enable with `--features quotes`)

Without it: no quote code, no Settings rows (the background images stay)

### `spell`

spell check in the Markdown source editor (Settings toggle, off by default): red underline under unknown words outside code, math, links, tags, front matter and HTML; right-click for suggestions or "Add to dictionary"; dictionaries in UTF-8, ISO8859-1 or ISO8859-15 (the `.aff` `SET` line; another encoding switches only that language off, with a notice); a hyphenated word is right as a whole, joined without hyphens (when every later part is capitalised), or when each part is, alone or with its hyphen (`Adress-` from German compound first parts; only wrong parts are underlined; `teh-2` still checks `teh`); suggestions are filtered through the same check, so a chosen one is never flagged. While a paragraph is edited, words already known to be wrong keep their squiggle until the recheck arrives (only new words wait); measured with `bench_decorate_an_edited_paragraph` (test profile, 60-word paragraph, cache miss): 7.0-9.6 µs with no known bad words, 7.6-10.9 µs with 1000 (3 runs); `typing_in_a_paragraph_keeps_its_squiggles`: the squiggle vanished on 6 of 6 keystrokes before, 0 after; `bench_spell_keystroke_frames` keystroke frame median 1.83-2.34 ms before, 2.10-2.49 ms after (3 runs each, shared machine, within noise). The paragraph cache (8192 paragraphs) drops the least recently used half when full; measured with `bench_paragraph_cache` (dev profile, 3 runs each, LRU vs the earlier FIFO): hit 5.0-5.3 vs 5.2-5.4 ns, hash + miss of a 60-byte paragraph 12-16 vs 14-16 ns, insert 31-37 vs 27-31 ns (the eviction pass, amortised). An abbreviation is right when the dictionary or the personal list has it with its dot (`bzw.`, `usw.`). The worker also caches each word's verdict (65536 words, cleared when full, on a dictionary or personal word change and on a language change), so an edited paragraph rechecks only new words; `bench_recheck_after_one_edit` (release, 50 000-word synthetic dictionary, 2000-word paragraph, median of 20): recheck after a one-char edit 0.82-0.86 ms without the word cache (`MAX_VERDICT_LEN` set to 0), 0.29-0.46 ms with it (4 runs each, shared machine)

Without it: no spell code, no `spellbook`

Dictionaries are searched in `<config>/hunspell` first, then in "Dictionary folders" (docs/spell.md). Personal word list entries may carry endings (`zeilenbasiert/e,es,en,er,em` accepts each form; docs/spell.md). Settings, "Personal word list" shows `spell-words.txt` with its path, Open file / Reveal in file manager, × per word and an add field; adding and removing run on the spell worker (removal rewrites the file through a `.part` file and a rename) and clear the word-verdict cache. The list is a virtualized scroll area (8 rows high)

### `spell-download`

Settings, Spell check, "Download dictionaries": a selector of 20 common languages (LibreOffice Hunspell dictionaries at tag `libreoffice-24.8.4.2`, raw GitHub URLs in `crates/app-core/src/spell/download.rs`); the download runs on its own thread (Downloading with a spinner, Failed with the reason and Retry), checks that the `.dic` starts with a word count and that the engine can decode the pair, writes `<id>.aff` then `<id>.dic` into `<config>/hunspell` through `.part` files and reloads the spell worker, so the language shows up switched on. Downloaded languages have Remove. HTTPS through ureq 2 with native-tls, the client typst-kit already uses for `@preview` packages (no new crate in Cargo.lock)

Without it: no download row and no `ureq` from this crate; dictionaries from the folders still work

### `updater`

Checks `https://api.github.com/repos/<REPO>/releases/latest` (`REPO` in `crates/app-core/src/lib.rs`: `Yato238minus1/iron-sheets`, which also builds the README link of "About iron sheets") and compares its tag with the build's version (semver; a pre-release is older than its release). Settings, General, "Automatic updates": Off, Check and notify (default), Download and install automatically. The startup check runs at most once a day (`update_checked` in the config), on frame 3 and on its own thread, only in the real binary (not in `--bench-startup`, `--screenshot` or the UI tests); "Check for updates" in the command palette checks now. A notice above the right end of the status bar shows each state: Checking (palette only), Update available x.y.z with Download & install, Release notes, Later; Downloading N%; installed with Restart now and Later; failed with the reason and Retry. Every notice (this one and the left-hand toasts) has an x button that closes it at once (here the same as Later). Up to date is a status bar message; a failed background check is a status bar error, not a notice.

Install: downloads `SHA256SUMS` and the bare executable asset of this platform (`iron-sheets-x86_64-unknown-linux-gnu`, `iron-sheets-x86_64-pc-windows-msvc.exe`; other platforms get "Open release page"), refuses it unless its SHA-256 matches, writes `<exe>.new` next to the running executable with its permissions, renames the running file to `<exe>.old`, renames the new one into place (rolls back if that fails) and removes `.old` (on Windows a running exe cannot be deleted, so the next check removes it). Restart now quits through the normal Quit (unsaved notes are saved or asked about) and starts the new executable after the window has closed (a cancelled quit drops the restart). When the executable lives under `/usr`, `/nix`, `/snap`, `/app` or `/var/lib/flatpak` (a package manager's), when its folder is not writable or the release lacks the asset or the sums, the button is "Open release page" instead. HTTPS through ureq 2 with native-tls (already in the tree for `typst-packages`); SHA-256 from `sha2` 0.11 (pure Rust, MIT/Apache-2.0). Releases: [release.md](release.md)

Without it: no update check, no Settings row, no `sha2`; the `update_mode` config field is ignored

### `wayland`, `x11`

Linux windowing backends (Windows ignores them); a Linux build needs at least one

Without it: no window on Linux without one

### `accesskit`

the screen-reader tree (AccessKit, drops the zbus stack on Linux)

Without it: widgets still carry names, but no assistive technology sees them

### `image-extra`

gif, webp and bmp images

Without it: those images show the "could not load" state (Typst and resvg link the decoders anyway when on)

### `excalidraw`

`.excalidraw` / `.excalidraw.md` viewer and `![[drawing]]` embeds

Without it: `.excalidraw` files are other files, `.excalidraw.md` plain Markdown

With `typst` as well, handwritten math in a drawing converts to Typst and LaTeX ("To math" in the drawing toolbar, the
right-click menu on the drawing, palette `excalidraw.to_math`; guide: "Excalidraw to math"). The recognizer is
`iron_sheets_symrec::expr` (pure, no new dependency): strokes in drawing order are grouped into symbols by a dynamic
program over 1-4 consecutive strokes (symrec top-5 per group on a math alphabet of digits, Latin, Greek, operators,
relations, brackets, `√ ∑ ∏ ∫`, plus rules for bars, `=` and dots), laid out as a tree (fractions, roots, big-operator
limits, super- and subscripts from class-aware baselines), re-ranked with a small grammar (brackets pair, operators
between operands, `1`/`l`/`|` and `0`/`o` by neighbouring digits, a Latin prior over look-alike Greek) and emitted as
Typst and LaTeX from the same tree. Group classification runs on up to 8 threads, the whole recognition on a worker
thread (never the UI thread); per-symbol correction re-lays out the tree on the UI thread (µs). Measured 2026-12-10,
release, 12-core machine shared with other builds (load average 8-25), `cargo run --release -p iron-sheets-symrec
--example expr_eval -- seeds=3`: engine build (templates) 90 ms once, on the worker; 480 simulated formulas (40
formulas x 4 pen fonts x 3 seeds, 7 strokes on average): expression rate 37.3 %, symbol rate 78.9 %, recognition 9.3 ms
average, 25 ms max; an 84-stroke line 41 ms (budget was 50 ms for 60 strokes; group classification serially was
32 ms average / 126 ms max). With the Lilex pen font alone (`tests/expr.rs`, debug): 43.3 % / 80.7 %. These are
simulated strokes (font skeletons with distortion), not real handwriting (`docs/issues/symrec-expr-limits.md`).

### `pdf-view`

`.pdf` viewer tab (`hayro` pure-Rust rasterizer, default on): virtualized page column sized from page metadata, background parsing and rendering, bounded LRU page and thumbnail texture caches, zoom controls (`Fit width`, `Fit height` (the tallest page fits the pane height, refitted on resize), `100%`, zoom in/out, wheel/pinch), page number input and prev/next navigation, keyboard navigation while no text field has focus (Up/Down scroll by 40 points, PageUp/PageDown and Left/Right (Left/Right scroll sideways instead when the page is wider than the pane) go to the previous/next page, Home/End to the first/last page; `pdf::pdf_arrow_keys_scroll_and_turn_pages_unless_typing`), toggleable virtualized thumbnail strip, dark-mode color invert toggle (hidden in professional mode, which shows pages and PDF embeds in their own colours and keeps the tab's choice for later), and dedicated error/encrypted PDF states. Zoom mode, invert and the position (page plus fraction, so a different window size after a restart still lands on the same page) are saved per tab with the session; the PDF itself is loaded only when the restored tab is first shown.

The Typst preview is the same viewer when `pdf` is on as well: after each compile the engine exports the document to PDF in memory (`Engine::pdf`, on the render worker; 10 A4 pages with math: 8 ms after a 12 ms compile, release) and the viewer loads it from memory, so a `.typ` preview has find, text selection and copy, thumbnails, page input, invert and copy-link like a `.pdf` tab; a click jumps to the source and the scroll map comes from the compile's anchors. A new version keeps the last pages on screen until its own are drawn (no blank frame). Without `pdf` or `pdf-view`, or when an export fails, the preview draws the pages with `typst-render` as before.

Markdown preview engine (Settings > Preview, needs `typst`, `pdf` and `pdf-view`): "Typst (PDF)" previews a Markdown note through this viewer too. After the typing pause the note goes through `iron_sheets_md::typst_out::to_typst` (the app's own Markdown parse, then escaped Typst markup; 5 016 lines / 78 KB in 3.9 ms, 3.5 ms of it the parse, release) and is compiled like a `.typ` note. Wiki-links and images resolve through the index to root-relative paths; a target outside the workspace folder or missing shows red. Math follows the Math syntax setting (Auto converts a formula only when it looks like LaTeX). Clicks, diagnostics and the scroll map are mapped back from Typst lines to Markdown lines (block granularity). Limits: [issues/md-typst-conversion-limits.md](issues/md-typst-conversion-limits.md).

`.typ` files embed and preview like PDFs (needs `typst` and `pdf` too): `![[Doc.typ]]`, `![[Doc.typ#page=2]]` and `![](Doc.typ)` in the Markdown preview, Live and Source boxes, and the hover popup on a `[[Doc.typ]]` link show the compiled page. Ctrl+click on an embedded page (`.typ` or `.pdf`) opens the file at that page (Ctrl+Shift+click or middle-click: in a new tab); a plain click opens nothing: on a Source or Live embed box it puts the caret on the embed's line, on a page Live shows for `![](Doc.typ)` it does nothing (as on a rendered formula; its `</>` button shows the source), in the preview it does what a click does anywhere else there. The page's tooltip says "Ctrl+click to open". Each embedded file is compiled by the Typst engine as its own document (text from the open buffer, else read once in the background), its in-memory PDF goes to the viewer under a key of its own (so an open tab's preview of the same file never fights it over versions); while it compiles the box shows the page skeleton, a file that never compiled shows the first Typst error. Edits in an open tab update the embeds after the compile; an embedded file that is not open is not re-read when it changes on disk. An `![[…]]` embed of a note or file (not an image) alone on its line is a box in the preview even when text sits on the line directly above or below it (no blank line needed); the rest of the paragraph renders as text around it. Images on their own lines stay inline, as in GFM.

Setting "Typst embeds show" (Settings > Preview > Embeds & hover): Pages (default) or Source. Source shows the `.typ` file's text instead of its pages, read-only, in the same places (`![[Doc.typ]]` in the preview, the Source and Live boxes and the `[[Doc.typ]]` hover popup; `![](Doc.typ)` image syntax keeps showing the page). The preview and the hover show it as a ```` ```typst ```` code block of at most 24 lines followed by "… N more lines"; the editor boxes show the file as a read-only nested editor, capped at the box height. A `#page=N` or heading fragment is ignored there (docs/issues/uiegui-typst-embed-source-limits.md). Nothing is compiled. The text comes from the open buffer, else from the embed worker or the prefetch thread (background read); switching the setting re-lays out the embeds (it is part of the embed cache key). ```` ```typst ```` fences in Markdown are coloured by the Typst highlighter with `typst` and `codehl` on. Without `typst`, `pdf` or `pdf-view`, `.typ` embeds always show their source.

A page link copied from a `.typ` preview keeps the extension (`[[Doc.typ#page=3]]`) so it cannot resolve to a `Doc.md`; following it opens the note with its preview at that page.

Without it: `.pdf` files are plain other files and open externally

### `webview`

browser tabs (off by default: `--features webview`): "New browser tab" (File menu, palette, the empty tab's page) gives a tab with back / forward / reload, an address field (Enter opens; a bare host gets `https://` (`http://` for localhost and loopback addresses); only http and https; anything that is not an address, such as words with spaces or a single word without a dot, goes to the search engine of Settings > General "Search engine": Brave (default), DuckDuckGo, Google, Startpage or Custom with a `%s` address template; the words are percent-encoded, a space becomes `+`; a non-web scheme such as `file:` or `javascript:` is refused, not searched) and "Open in system browser"; Ctrl+Shift+O opens one (rebindable in Settings); the page is drawn by a helper process per tab, which is the same binary started as `iron-sheets --webview-helper` (no setup: `cargo run -p iron-sheets --features webview` is all; wry 0.58; `IRON_SHEETS_WEBVIEW` may name another helper program). Linux: the page is in the tab: the helper paints WebKitGTK 4.1 into a `gtk::OffscreenWindow` (gtk 0.19, `WEBKIT_DISABLE_DMABUF_RENDERER=1`, no overlay scrollbars), compares it with a shared-memory file in `$XDG_RUNTIME_DIR` (memmap2) and sends the changed rectangles; the tab uploads only those into its texture, one texel per screen pixel, and the page is zoomed to the screen's scale. The tab's pointer (move, click, drag, wheel), keys, typed text, input-method compositions (IBus, fcitx; on after a click into a text field: the preedit is drawn underlined at the click, the commit goes to the page as text, a click ends it), paste, copy / cut (Ctrl+C / X) and focus go to the page; select menus are drawn in the tab (arrows, Enter, Escape), the pointer shows links and text fields; the right button opens the tab's own context menu instead of the page's (Back, Forward, Reload, Copy, Select all, Open page in system browser and, over a link, Open link in new browser tab / in system browser, Copy link address; Escape closes it). Measured on this box with a scrolling test page: 0 frames while it is still, a blinking caret or a typed letter sends three 16-pixel-high strips instead of the whole page. Limits: the input method's candidate window sits at the last click, not at the field's caret, and a field reached with Tab gets none; the context menu has no page-specific entries (images, spelling); a file chooser opens as its own dialog, more CPU than a native view (each changed frame is copied twice). When painting offscreen fails (no surface, or WebKit aborts before its window is up) the page falls back to a window of its own: the tab says so and why, with "Show window". Windows: the page is a WebView2 child window inside the tab (in-process wry, no helper; hidden while an egui menu or window covers it; type-checked only, not yet run on Windows). Its bounds are the tab rectangle times egui's `pixels_per_point` (display scale times the app's UI zoom; it used the display scale alone, so with a UI zoom other than 100% the page sat at the wrong offset and size), through the layer's transform, with both edges rounded (`webtab::child_bounds`, unit-tested). With the feature on the binary links WebKitGTK/GTK on Linux, so it needs `libwebkit2gtk-4.1` installed to start at all; cost measured in release on this Linux box: about +30 ms before `main` on every start (145 instead of 12 shared libraries; `--version` 3.7 -> 36.2 ms), the first frame after `main` is unchanged (`--bench-startup`, median of 5: 77.7 -> 73.5 ms), binary 69.3 -> 69.9 MB. The tab shows each state: address field with recent addresses, "Starting browser...", the page title with Loading / Loaded until the first frame, "Browser helper missing" (the path looked at, what it needs; Retry, system browser), "Browser window closed" / "crashed" (Reopen, system browser, Close tab). The helper starts on a thread when the tab is first shown, is told over stdin/stdout JSON lines and ends with its tab; no repaint while waiting or while the page is still. Settings: "Open web links in a browser tab" (default off: the system browser). Browser tabs come back with the session (address only), recent addresses are kept in the config. In a window of its own, on Wayland the compositor places and may refuse to raise it

Without it: no browser code; a browser tab in a saved session shows "Browser tabs are not in this build" with "Open in system browser"

### `terminal`

terminal tabs (default on; `alacritty_terminal =0.26.0`: VT emulation, 10 000 lines of scrollback and the PTY, ConPTY on Windows; pure Rust, Apache-2.0, adds `vte`, `rustix-openpty`, `signal-hook`, `home` on Unix and `miow`, `windows-sys 0.59` on Windows). View > New terminal, the palette, Ctrl+Shift+` or Ctrl+; (the key right of L: Ctrl+Ö on a German layout, which egui reports by its physical key; both rebindable) turns the blank active tab into a terminal or opens a new tab; several can be open and each is a dock tab (split, other window). The shell is `$SHELL` (Unix, else the passwd entry) or `powershell` (Windows), or the program in Settings > General > "Terminal shell"; it starts in the workspace folder of the active note (else the first workspace folder, else the home folder) with `TERM=xterm-256color`, `COLORTERM=truecolor`. A tab's shell starts when the tab is first shown, on a thread (`Session::spawn`); one alacritty PTY thread per terminal reads and parses the output. Its listener sets a dirty flag and calls the app's waker only when the flag flips from clear to set, so a burst of 10 000 output events wakes the UI once until the next frame takes a snapshot (unit test). The frame copies only the visible cells (colours resolved: 16 ANSI, 256 indexed, truecolor, bold as bright plus a double draw, dim, inverse, italic, underline, strikethrough, selection) and only when the flag is set; rows are painted as one galley per run of equal style (egui's layout cache keeps unchanged runs). Keys: text, Enter, Backspace, Tab / Shift+Tab, Esc, arrows, Home / End, PgUp / PgDn, Insert / Delete, F1-F12, Ctrl+letter and Ctrl+symbols, Alt as ESC prefix, xterm modifier codes, application cursor mode (`terminal::tests` in ui-egui). While a terminal has focus the app keymap gives way: only Ctrl+Shift shortcuts (except Ctrl+Shift+C / V) and Ctrl+Tab / Ctrl+Shift+Tab are dispatched (`keys_egui::passes_terminal`), Tab / arrows / Escape stay in the terminal (focus lock filter), Ctrl+C / Ctrl+X (egui Copy / Cut events, decided by the modifiers) send `^C` / `^X`, a Copy key without Ctrl copies the selection, Shift+Delete (Cut on Windows) is sent as Shift+Delete. Mouse: drag selects, double-click selects a word, Ctrl+Shift+C copies, Ctrl+Shift+V or Ctrl+V pastes (bracketed paste when the program asked for it), the wheel scrolls back (in the alternate screen it sends arrow keys); typing scrolls back to the bottom. A size change resizes the grid and the PTY only when the cell count changes. States: "Starting shell..." until the PTY is up, running, ended ("The shell exited with code N" with Restart or Enter; the last output stays), failed to start (the reason, a pointer to the setting, Retry). Input typed or pasted before the PTY is up is queued and sent once it is (unit test). A start folder that no longer exists falls back to the home folder. Closing one tab while a program runs in the foreground (Unix: the foreground process group of the PTY, `tcgetpgrp` on a duplicate of its descriptor, is not the shell) asks "Close terminal?" first (kittest). Closing the tab drops the session: `Shutdown` to the PTY thread, which hangs up the shell (SIGHUP) and reaps it; the shell process is gone from `/proc` after closing (unit test and kittest). Terminal tabs are not saved with the session.

Measured (`cargo test -p iron-sheets --profile perf --test perf terminal -- --nocapture --test-threads 1`, this Linux box, 1700x1100 window = 166x60 cells): idle frame with a terminal tab median 0.20 ms, p90 0.26 ms, and 0 of 300 idle frames asked for another frame (no cursor blink, no polling); `yes` with a 140-character line flooding the terminal: frame median 1.27 ms, p90 1.71 ms, max 5.56 ms, every frame repaints while output flows, Ctrl+C stops it at once. Limits: [issues/terminal-limits.md](issues/terminal-limits.md); the Windows ConPTY path is type-checked only.

Without it: no terminal code, command or setting row (the `terminal_shell` config field stays)

### `collab`

shared notes and folders over the internet, peer to peer (off by default: `--features collab`; [plans/collaboration.md](plans/collaboration.md) C1-C3, C6 in part): the **Collaboration** menu (next to File, also in the palette) has Share note, Share this note's folder, Share folder... (system folder dialog), Join shared note..., Copy ticket (the active note's share, else the newest), Stop sharing or leave this note, and the Live collaboration panel; the file tree's context menu has "Share..." (note or folder) or "Stop sharing" on what you host, a tab's context menu "Share this note" / "Stop sharing". A share gives a ticket to copy; joining opens a note as a new file in `<config>/shared/` with its own name and extension (plain text extensions such as `.md`, `.typ`, `.txt`, `.csv`, `.json`, `.toml`, `.yaml`, `.tex` and files without one stay as they are; any other extension gets `.txt` appended so nothing runs or renders on double click), a folder as a new folder there with every note at its relative path. A folder share takes every text note below the folder (recursive; hidden folders, images, PDFs, files over 5 MB (by size, before reading) and unsafe names skipped; the walk stops at 500 notes; editor backup and temp files are not picked up later) and adds notes the host creates in it while it is shared (seen by the file watcher, so the folder must be in a workspace root); one connection carries all of its notes (frames name the note; the host sends the file list first, the guest checks every path part: no `..`, absolute, drive or device names, hidden or control characters, at most 16 levels; the host answers each note's first sync only while its send queue to that guest has room, so a folder larger than the 32 MB queue still joins). Sharing a folder walks and opens its notes on the UI thread (500 notes of 2 KB: 14 ms, a note added later 38 µs, a watcher event for a note already shared 0.13 µs; dev profile, `sharing_a_folder_of_500_notes_timing`). Limits: [issues/appcore-collab-folder-shares.md](issues/appcore-collab-folder-shares.md). A shared note stays loaded and synced when its tab closes. Edits merge live through a yrs (Yjs CRDT) mirror (about 3 µs per keystroke on a 100 KB note, 6 µs on 5 MB; notes up to 5 MB), every tab's selection follows a peer's edits, undo takes own edits only; only the host takes in changes on disk. Transport: iroh QUIC (dial by key, relay + hole punching, encrypted) on a tokio runtime built on the first share or join, nothing before; frames are decoded on its threads; no wake-up while a session is idle (0 in 3 s, measured on loopback: listen 4 ms, join + sync 8 ms). The "Live collaboration" panel (a sidebar view like the calendar, dockable in either sidebar or the main area; the panel command, Join and every share bring it to front) has your name, caret colour and the "Animate other people's carets" switch, the share buttons, every active share with its name, path, role (hosting or joined, note or folder with its note count and skipped count), state (starting, waiting with the ticket, connected, host left, host stopped, failed) with Copy ticket / Copy link / Retry / Stop sharing or Leave (Delete copy / Keep copy once the host stopped), everyone in it with their colour, the note and line their caret is in, a Go to and a Follow button, a folder's notes with who is in each, and the join field; a failure or a host that left also shows a toast with Retry. Presence: the peer's selection and caret show in the colour the peer chose (Settings > General > "Your caret colour", sent with the presence so every instance shows the same colour; empty = one of eight colours from a random per-run id). The remote caret is drawn by the local caret's code: same width, glide, trail and blink, a small flag at its top, its owner's name on a coloured label while the pointer is over it, and a bar in the gutter; "Animate other people's carets" off keeps them solid and still (no repaint for them). Also "N people" in the status bar, the people in the window, and a shared note's tab title ends in "· shared" (hover: role and people); sent on connect and on selection change, at most every 50 ms, taken only from connected peers (the host relays each guest's presence to the others and tells them when one leaves); the positions are CRDT positions, resolved once per new presence or peer edit (5 MB note after 2500 scattered edits: 39 µs, making one 43 µs, release) and mapped through own edits; the name is a setting (empty = "Guest"). Joined notes are in the workspace root `<config>/shared` ("Shared with me", added on the first join). Leave closes the copy's tab without asking, deletes the copy and, when nothing else is left in it, the folder and the root this join added; a host that only dropped keeps everything until Leave. Several guests per shared note: the host is the hub and relays each guest's edits to the others (re-encoding a guest's 1-char update costs the host about 0.3 µs on a 100 KB and on a 5 MB note, release, `collab_perf`; before there was nothing to relay; [adr](adr/appcore-collab-hub-and-guest-cleanup.md)). A ticket is a password: everyone who has it can edit the note (or every note of the folder) while it is shared; tickets and frames of builds before folder sharing (`iron-sheets-share-1-`, wire version 2) are refused with "from an older version"; this build speaks wire version 5 (version 4 added the password proof in the `Hello`, `Ended` frames and presence with the top line; version 5 the chat and comment frames, [adr](adr/appcore-collab-chat-comments.md)): a version 3 or 4 guest is refused with "this share needs a newer version of iron sheets: update it to join" (read before the whole hello, no wait), and an older host's refusal shows as "the host runs an older version of iron sheets"; Stop sharing is the only revoke (Retry keeps the ticket valid, sharing a closed note again makes a new one). The host checks the ticket's token in the first frame of every connection (5 s, nothing else is read before), answers a state vector once per connection and drops a peer that does not read. Privacy: the peer sees the name set in Settings ("Guest" when empty, never the OS user name) and where your caret is; the ticket carries the host's endpoint id and its LAN and public IP addresses; with the default (n0) setup the endpoint is published in n0's DNS and n0's relays carry traffic they cannot read; there is no network use except after Share, Join or Retry. Optional password per share (typed in the panel before sharing; the ticket says a password is needed, the join field then asks for it): both sides derive `K = PBKDF2-HMAC-SHA256(password, "iron-sheets pw v1" + note id, 600 000 rounds)` with `ring` (already in the tree through iroh's TLS; 145 ms in the test profile, on the network runtime's blocking pool, never the UI thread) and the guest sends `HMAC(K, keying material exported from this QUIC connection || "guest")` in its hello, so a recorded proof is useless on another connection; the host checks it in constant time; a password needs at least 8 characters (the panel says so and the share is refused); wrong passwords are limited by a global back-off: 10 wrong passwords within a minute block every password attempt for 1 minute, the next block lasts 2, then 4, ... up to 64 minutes, and a guest let in with the right password resets it ("too many wrong passwords: wait a minute"; iroh gives every dial a fresh endpoint id, so the per-id limit of 3 a minute only slows a careless guesser, see [issues/appcore-collab-password-follow.md](issues/appcore-collab-password-follow.md)); a wrong password removes the guest's empty copy and puts the ticket back in the join field with the reason (joining with the password over iroh on loopback: 124 ms including the guest's derivation). An `iron-sheets://join?ticket=...` link (Copy link) pasted into the join field becomes its ticket; opened through the registered link handler it fills the field and shows the panel, it never joins by itself. When the host stops, guests get an `Ended` frame before the connection closes (the iroh writer finishes its stream and waits up to 2 s for it to be read) and are asked to delete or keep their copy ("Always do this" stores Settings > General > "When a host stops sharing": Ask / Delete the copy / Keep the copy); a guest whose connection only dropped keeps the Retry toast. A note of a folder share that closes on the host (deleted, closed by force) ends only that note: the host drops it from the share and tells the guests (`Ended(id)`), the rest keeps syncing. Follow: a peer's presence also carries the first line shown in their active tab when it is the shared note; Follow (panel) opens the note they are on in the active tab, scrolls both panes to that line on every change and follows note switches, until you scroll (`PaneScroll::touched`), switch the tab, press Esc, click "Following ..." in the status bar or Stop following; it ends with a status message when they leave or when their note does not open within 2 s. Presence dots: up to four dots in the peers' colours on the tab and the file tree row of the note they are in (from data already polled, no extra work while nobody is connected). Other people's carets also show in the Markdown preview, mapped from source to preview like the own preview caret (Settings > General > "Show other people's carets in the preview", on by default because it costs one block lookup per peer per preview frame and only during a session; carets only, selections are not drawn there). Adds iroh + tokio + ring (about 110 crates to the lock; a release spike binary with iroh is 12 MB stripped); the Windows check needs the clang-cl environment below (ring)

Chat and ephemeral comments (wire version 5, [adr](adr/appcore-collab-chat-comments.md)): each share has a Chat section in the collaboration panel (Enter sends, Shift+Enter is a new line; name, caret colour and local time per message; the list is virtualized with cached row heights, only visible rows are laid out; the newest 500 messages are kept in memory, never on disk; a red count on the panel's sidebar icon and on its dock tab while the panel is not shown). Comments: select text in a shared note, right-click > Comment or palette "Comment on the selection", type it in the panel; the range is two yrs `StickyIndex` positions, highlighted in the author's colour in Source, Live and the Markdown preview (whole blocks there) with a margin marker (hover: the text, click: opens it in the panel), with a thread (Reply) and Resolve (removes it for everyone); comments live only while the share runs (the host sends its comments to every new guest; a guest drops them when the host stops). PDFs are not sent, but highlights and comments on a PDF (PDF context menu: Highlight / Comment, anchored to page + rectangles in PDF points) reach everyone in the share who opens a PDF with the same SHA-256 (hashed on a thread when a PDF is shown during a share). Limits per guest connection: 10 chat/comment frames a second (the guest checks the same limit and caps before sending and says why), texts 2000 bytes (controls and bidi controls removed), 100 comments per note or PDF, 50 replies, 2000 notes per share; a sender id held by another connection is refused and the host stamps every note with the name and colour of the sender's presence; only a comment's author or the host can resolve it. Numbers (release): 100 comments are mapped through an edit in 21 µs, plus their lines from the note's line index (18 µs with 100 comments at the end of a 5 MB note while the index is current, as the editor keeps it; 2.4 ms when the index of a 1 MB note has to be built first); the panel reads the stored line per frame (100 comments at the end of a 5 MB note: 0.1 µs, before: a prefix scan per comment per frame, 293 ms); placing comments from their CRDT positions when they arrive costs 1.3 ms each on a 1 MB note that is one CRDT block and runs at most 2 ms per frame (the 100 comments of a join show over about 60 frames, 117 ms in all); the PDF marks are rebuilt only when a share's comments change (one shared tooltip per comment); a guest's own message or comment appears with the host's echo; iroh loopback: join, one chat message and one comment in 15 ms (debug). `placing_100_comments_on_a_1_mb_note_timing`, `comment_lines_at_the_end_of_a_5_mb_note_timing`, `iroh_on_loopback_carries_chat_and_comments`. Limits: [issues/appcore-collab-chat-comments.md](issues/appcore-collab-chat-comments.md).

Without it: no CRDT or network code

### `plugins`

sandboxed WASM plugins (off by default: `--features plugins`; [plans/plugins.md](plans/plugins.md)). Slice P1 is in: plugin manifests (`<config>/plugins/<id>/plugin.toml`, parsed in `core::plugins`, not feature-gated) and the host core in `app-core/src/plugins/` (wasmi 1.1, the interpreter typst-library already links): a module is validated on load, may import only `iron.args`, `iron.reply` and `iron.host`, runs with a fuel budget per call (`FUEL_PER_CALL` = 190 M, about 250-270 ms), 64 MB of memory, 100 000 table entries, one memory / table / instance; events and replies are JSON (1 MB each), every guest number is checked (decoration ranges inside the text, on char boundaries, sorted, disjoint; caps of 10 000 decorations, 5 000 panel rows, 200-char toasts) and any trap or bad reply fails the plugin with its reason. `ADR: docs/adr/appcore-plugins-host.md`.

Slices P2 + P3 are in (`app-core/src/plugins/{module,worker}.rs`): the module `plugins` (toggle Settings > Plugins > Plugins, on by default when the feature is built) owns one host thread, started after the first frame, that lists `<config>/plugins` and parses the manifests only; a plugin is compiled and instantiated on its first event (its `Start` first). Approval: a plugin runs only when `config.plugins[<id>]` (a `PluginGrant { enabled, read, write }`) is enabled and grants at least the permissions its manifest asks for, so a new plugin or one that asks for more waits; one toast per session says "N new plugins" with Review (opens Settings > Plugins). That page lists every plugin folder with name, version and state (not approved, enabled, disabled, failed: reason, slow: last call over 100 ms), Enable / Ignore for a new one, Enabled and permission checkboxes, Retry, Open folder, the last 20 log lines, and Reload / Open plugins folder ("No plugins in <path>" when empty). The manifest's commands become palette rows (the plugin's name as the hint) and run as `Command::Plugin { id: "<plugin>/<cmd>" }`; toasts show as "<plugin name>: text". Save, doc changed (300 ms debounce, newest version per path) and file changes (1 s debounce, `IndexChanged { generation }` = count of change batches) reach only enabled plugins that subscribe; nothing is queued to the thread when none does. A trap, out of fuel or bad reply drops the store, hides its commands and shows "Plugin X stopped: reason" with Retry; retry and reload are manual only. Host requests: `log` works for every plugin, read requests are denied without the read grant (answered since P4, below); without read, events carry no paths. Idle: the thread blocks on `recv()` and wakes 0 times in 3 s with an enabled plugin (unit test); no thread when the feature or the toggle is off. Palette commands "Plugins: reload" and "Plugins: open folder".

Measured (release-speed `perf` profile, this Linux box, `cargo test -p iron-sheets-app-core --features plugins --profile perf --lib plugins::tests::measure -- --ignored --nocapture`, medians): instantiate a 194 B module 47 µs, a 214 KB module 2.0-2.3 ms; empty call (encode event, call, decode and check the reply) 0.37 µs; 1 KB event echoed back 1.2 µs; a 50-paragraph decorate batch with the WAT fixture (scans the event byte by byte in the guest) 0.16-0.19 ms; an endless loop uses up the 190 M fuel of one call in 269 ms (134-142 ms per 100 M over two runs). Binary size (release, fat LTO, stripped, Linux): the minimal build grows 16 397 888 -> 16 404 688 bytes with `plugins` (+6.8 KB: nothing calls the host yet, so LTO drops wasmi); a probe binary that loads and calls one plugin through app-core grows 287 800 -> 1 439 064 bytes (+1.15 MB), the cost to expect in the minimal build once P2 calls the host. The default build already links wasmi through typst-library; its delta was not measured (two more fat-LTO default builds).

Slices P4 + P5 are in. Read requests (with the read grant): `read_note` answers the saved text of a note inside the workspace roots (CRLF and BOM normalised, at most 4 MB), `list_notes` the indexed notes (optionally under a folder) with their titles, `links` / `backlinks` the resolved, deduplicated paths; the index is read with `try_read`, so a busy indexer answers "unavailable" and is never waited for; a path outside the roots is denied. Writes (with the write grant): a reply's `edits` to one note become one transaction, one undo step, applied only when the version still matches and the note has no unsaved changes (else dropped with a log line); `insert` types at the caret; `create` makes a new note from a plain file name (never overwrites, picks `Name 1.md`) and opens it; `open` (read) opens a note at a line. A denied field is a log line in Settings > Plugins. Decorations (`decorate = true` + read): the editor asks only laid-out, non-empty Markdown paragraphs; the answer is cached by paragraph text, so an edit asks its paragraph again and nothing else (unit test and kittest); all queued paragraphs of a wake-up go to a plugin in one `Decorate` event (at most 64 paragraphs / 256 KB); squiggle (red), underline (link colour) and highlight (the `==mark==` background) are painted, also overlapping, and only the paragraphs whose answer arrived are styled again. Cost, perf profile, 100 KB note in Source, 40 keystrokes, four interleaved runs on a busy machine, plugins module off vs. the decorate fixture on (every paragraph decorated): keystroke frame median 0.83 / 0.79 / 0.81 / 0.75 -> 0.83 / 0.83 / 0.84 / 0.85 ms (+0.04 ms on average); the next frame, which styles the answered paragraph, 0.36 / 0.30 / 0.31 / 0.27 -> 0.58 / 0.57 / 0.58 / 0.57 ms; one paragraph asked per keystroke (40 of 40). Before decorated paragraphs stopped counting as pending, every answer restyled all decorated paragraphs on screen: next frame 0.23 -> 1.04 ms on a quiet machine (`cargo test -p iron-sheets --features plugins --profile perf --test perf -- plugins_perf --nocapture --test-threads 1`).

Slices P6 + P7 are in. Panel: each reply's `panel` (title, up to 5 000 rows of plain text, each optionally opening a note or running one of the plugin's own commands) replaces that plugin's section in the sidebar view Plugins (palette "Show plugin panels"); a row with neither sends `panel_row` to a `panel` subscriber. Sections: every approved, enabled plugin that subscribes to `panel` or has sent one; designed states for loading ("Reading the plugins folder..."), none ("No plugin panels" with a link to Settings > Plugins), a section not filled yet ("No rows yet"), a failed plugin (its reason with Retry) and a dead host thread (Reload). Opening the view starts the `panel` plugins that have not run yet. Rows are checked on the host thread (paths resolved inside the roots, needs read; commands must be declared) and again on click; a click on a panel the plugin has since replaced is dropped. Arrow keys / Home / End / Page keys move over rows that do something, Enter runs, Esc returns to the editor. Lines are mapped from sections on the fly, nothing is copied per frame, so only visible rows are laid out: two plugins with 5 000 rows each (10 002 lines), test profile, harness frames: 1.00 / 1.08 ms per scrolled frame, 0.79 / 0.92 ms still, against 0.68 / 0.53 ms for the Files view of the same window scrolled (two runs; `cargo test -p iron-sheets --features plugins --test it plugins::plugin_panels -- --nocapture`). Sample plugin `plugins/sample-wordcount/` (own cargo workspace, no dependencies) and the author guide [plugins.md](plugins.md); its kittest is `#[ignore]` (needs the `wasm32-unknown-unknown` target). Security pass: on Windows the config-dir check now folds case, trailing dots and spaces, and refuses 8.3 short names and NTFS stream names below a root (`adr/appcore-plugins-host.md`).

Chess plan slices P1-P4 are in ([plans/chess-plugin.md](plans/chess-plugin.md)). Panes: a manifest's `[[panes]]` become palette rows that open a dock tab (`Tab.pane = "<plugin>/<pane>"`, saved and restored with the session; designed states for plugins off, loading, missing, not enabled, failed with Retry, waiting) whose content is the plugin's `pane` reply: a panel plus an optional grid (`cols` up to 64, up to 4 096 cells of at most 8 characters, `#rrggbb` colours, `dot` / `ring` / `frame` marks), drawn as square cells that fill the pane, click or arrow keys + Enter send `panel_cell`; a click on an older grid of the same shape still counts, one on a grid of another shape is dropped. Pane grids use a 6 KB subset of Noto Sans Symbols 2 (OFL-1.1) for the chess glyphs U+2654-265F, added as last fallback to the UI and text font families with the `plugins` feature. Live text: `read_note` with `"live": true` answers the open buffer and its version (the host sends each open note to the plugin thread once per version while a plugin with `doc_changed` + `read` runs), an `edits` reply from such a read applies to a note with unsaved changes (also a shared one), and `doc_changed` then covers every open note; `[events] doc_changed_ms` (at least 50) shortens the debounce. Sample `plugins/sample-chess/` (shakmaty 0.30.1 without the 694 KB magic tables, wasm 125 534 B): board, legal-move dots, last move / selection / check tints, promotion choice, mate / stalemate / insufficient material / threefold / fifty-move ends, resign, flip, new game; the game is the PGN of a ` ```chess ` block, every move a small edit of it, so two peers of a collaboration share play on one note and an illegal text shows as an error. Measured (perf profile, this Linux box, `cargo test -p iron-sheets-app-core --features plugins --profile perf --lib measure_sample_chess -- --ignored --nocapture` after the app's `sample_chess` kittest built the wasm; medians): load + `start` 1.92 ms; a selecting click 0.51 ms, a moving click (replay the PGN, validate, write the edit, new 64-cell grid) 0.57 ms, plugin call plus reply check, native equivalent about 12 µs. In the test profile (wasmi at opt-level 0) the same calls take 40 / 14 / 16 ms. Harness frames (test profile) with the 8x8 grid pane shown: 0.84 / 1.23 ms against 1.00 / 2.26 ms for a note in the same window (two runs, busy machine; `cargo test -p iron-sheets --features plugins --test it plugins::a_plugin_pane -- --nocapture`).

Without it: no WASM host in app-core; `core::plugins` still parses manifests (no new dependency)

### `graph`

graph view of notes and links ("Open graph view", View menu and palette; also the sidebar view "Graph"; guide: [guide.md](guide.md#graph-view)). Model (`crates/app-core/src/graph.rs`): one node per indexed note, an edge per resolved wiki or Markdown link (deduplicated, undirected), optional nodes for linked non-note files and unresolved targets; filter terms (name part, `tag:x` / `#x` with sub-tags, `path:x` on "root folder name/folder"), orphans, local mode (breadth-first from the active note, depth 1-3); colour = first matching colour group (Settings > Extensions > Graph view, `query #rrggbb` per line), else a fixed palette colour hashed from the first tag (`tag_color`, case-folded); the group (or first tag) is also the cluster for tag gravity. Layout (`crates/core/src/graph.rs`, no dependency): velocity Verlet with d3-style cooling (alpha 1 -> 0.002 in about 300 steps, stop below), Barnes-Hut repulsion (quadtree over contiguous index ranges, theta 0.8, rayon over nodes), degree-weighted springs, centre gravity and optional per-group gravity; deterministic for a seed (phyllotaxis start), unit tests for energy decay and settling, Barnes-Hut vs. the exact sum (relative error < 10 % at theta 0.8, < 2 % at 0.4, exact at 0), determinism, pins, coincident points and group gravity. The layout runs on its own thread (`graph-layout`, with its own rayon pool of up to 4 threads, so it never queues behind the indexer): it builds the model from the index on a `Build` (only the last `Build` of a batch of messages), keeps every node's last position and pin by path for as long as the view lives (also nodes a filter hid; new nodes start at their neighbours' centre), reheats only when nodes or edges changed (alpha 0.3, 1.0 for a fresh layout), runs 12 ms slices and puts positions and pins (`Arc<[[f32; 2]]>`, `Arc<[bool]>`) into a one-slot mailbox at most every 33 ms, waking the UI only while the view was drawn in the last 500 ms; once settled it blocks on its channel. Pins and releases name the note by path, so a rebuild during a drag pins the dragged note; pinned dots get a ring. A workspace switch (a new index) drops the worker and starts over with the new index. The view sends a `Build` when its options change (the filter field 150 ms after the last keystroke) and 300 ms after the index generation stopped changing (typing that does not change links moves nothing); it draws edges (thin quads) and nodes (8-segment discs) culled to the view into one `egui::Mesh`, cached while positions, pan, zoom, hover, drag and the theme colours are unchanged; labels only when zoomed in (zoom >= 1.4, or 40 or fewer dots in view; at most 300) and for the hovered dot's neighbours. States: "Indexing notes...", "Laying out the graph...", no folders, no notes, no match for the filter, no open note (local), no links (orphans off), "No links between these notes yet" over a linkless graph, worker failure. Idle: 0 repaints once settled (`global_graph_hover_and_click_open_notes` checks no immediate repaint). Limits: [issues/uiegui-graph-view-limits.md](issues/uiegui-graph-view-limits.md).

Measured, synthetic workspace of 5 000 notes with 4 random wiki-links each (19 990 distinct links, 12 tags), harness window 1100x720 (the graph tab gets a 30 % split), perf profile, machine shared with two other builds (`cargo test -p iron-sheets --profile perf --test perf -- graph_perf --nocapture --test-threads 1`), two runs: first snapshot 31 / 78 ms after the command, settled 2.1 / 3.8 s (shown moving all along); frame median without the graph 0.19 / 0.28 ms, with the layout running 3.0 / 3.4 ms, settled with the whole graph in view 1.8 / 1.3 ms (with the mesh cache; 2.7 ms before it, one run), pointer moving over a node (mesh rebuilt for the highlight) 3.6 / 3.4 ms, zoomed in with labels 0.49 / 0.43 ms. Layout alone (`cargo test -p iron-sheets-core --profile perf --lib graph::tests::measure -- --ignored --nocapture`, same graph shape): 301 steps to settle, 6.5 ms per step single-threaded, 2.65 ms per step with rayon; the exact O(n^2) repulsion once: 34-36 ms. After the review round (own rayon pool for the layout, one-slot mailbox, pins by path, pinned rings, theme colours in the mesh key), one run on a quieter machine: first snapshot 40 ms, settled 1.2 s; frame medians without the graph 0.26 ms, layout running 1.49 ms, settled 0.64 ms, hover 1.21 ms, zooming 0.52 ms, zoomed in with labels 0.37 ms (the runs above and this one are not comparable in load; no regression is visible).

Without it: no graph view, command or sidebar view; the core layout code is still compiled (no dependency) and the `graph_*` config fields still load

### `system-fonts`

lazy system fallback fonts: CJK, Arabic, Hebrew, Indic, ... are found among the installed fonts when a note first shows such a character (not before; monochrome symbols too, never a colour emoji font: a font with a `COLR`/`CBDT`/`sbix`/`SVG ` table is refused; a missing font shows one status message and tofu; Linux needs e.g. Noto CJK installed; adds fontique)

Without it: those characters show as boxes

### `i18n`

German interface text and Settings > Appearance > Language (Automatic, English, Deutsch; live, no restart).
Automatic is the system language (`sys-locale`, read once, only when Automatic is in use): German for `de*`, else
English. Project Fluent catalogues `crates/app-core/lang/en.ftl` (generated from the sources) and `de.ftl`; decision
and backend comparison: [adr/appcore-i18n.md](adr/appcore-i18n.md); how to translate: [translating.md](translating.md).
Translated: every user-visible text, 1 394 messages: app-core (command titles, settings rows, help and headings,
keymap, status and notices, palette, Git, collab, spell, calendar, web view) and the egui frontend (menus, tabs,
dialogs, sidebar panels, Git UI, status bar, find bar, previews' waiting and failed states, toasts). Left English on purpose:
text written into notes (new Kanban lane, pasted image file names), Markdown alert titles, internal worker error
reasons inside a translated sentence, `git` command lines in hints, the debug overlay.

Cost, release unit test `i18n::tests::timing` with the shipped catalogue (`cargo test --release -p iron-sheets-app-core
--lib i18n::tests::timing -- --ignored --nocapture`): English `tr` 5.0 ns per call including the benchmark loop (one
thread-local and one atomic load, returns its argument; no catalogue is read, nothing allocated, so startup in English
does no translation work); switching to German the first time builds the table (both catalogues parsed, every message
formatted once) in 2.24 / 2.35 / 2.36 ms for 1 368 keys (three runs, 2026-12-03; it was 0.08 ms for 20 messages when L1
landed), on the UI thread before the first German frame, once per process; later switches 0 ms; German `tr` 15-18 ns,
so 150 labels in a frame cost 2.3-2.6 us; a plural (`trn`) formats per call, 0.35 us. The first switch is above the
2 ms the backend decision allowed: [issue](issues/appcore-i18n-shortcuts.md). Harness startup (creation and settle, best of 5,
`cargo test -p iron-sheets --test it i18n::startup -- --nocapture`): English 8.1 / 8.8 ms, German 8.3 / 8.7 ms (two runs), the same within noise (the German run builds its table only in the first of the five rounds). Binary: Fluent adds about
315 KB (spike, fat LTO; the app's own release delta was not measured).

Without it: English only; no catalogue, Fluent or `sys-locale` code; no Language row (the `language` config field
stays and is ignored)

## Binary size

Release binary size (Linux, default features, stripped): 61.15 MB with the release profile (fat LTO). `.cargo/config.toml` links Linux builds with packed relative relocations (RELR, `.rela.dyn` 2.5 MB -> 50 KB) and identical code folding (lld, rustc's default linker there since 1.90), and the root `Cargo.toml` builds cold crates (PDF export, bibliographies, Typst plugins, package download, D-Bus / screen reader, dialogs, clipboard) with `opt-level = "s"`; measured with thin LTO: 78.51 -> 75.11 (RELR) -> 72.46 (ICF) -> 70.03 MB (cold crates). The Linux binary needs glibc 2.36 or newer at runtime (RELR).

`[profile.release-min]` (root `Cargo.toml`, opt-in: `cargo build -p iron-sheets --profile release-min --no-default-features --features ui-egui,wayland,x11`) is the release profile with `opt-level = "s"`, meant for builds without Typst. Its size against `release` is not measured yet (the shared build disk had 20 GB free; two fat-LTO builds were not started).

## Measurements

### Wiki-link completion

The `[[` popup lists notes (without extension, or with extension when a note stem collides with a non-note file) and every other indexed file (with extension, folder dimmed); a name that exists twice is inserted as its path from the root, the way link resolution finds it again. It opens only on typing edits (`completion_on_type`, default on) or explicitly via `Ctrl+Space` (`editor.complete`), never on pure caret movement; `Ctrl+N`/`Ctrl+P` always navigate the popup, and `completion_arrow_keys` controls whether `Up`/`Down` navigate the popup or move the caret and dismiss it. Candidates are stored in a compact `CandIndex` (`masks: Vec<u64>` character presence bitmasks + lazy `dir`/`insert` materialization in `to_item()`) and rebuilt once per index generation without a hash map; an empty query takes the first `LIMIT` (50) pre-sorted items in O(1) without scanning or ranking, and `Wiki::popup` virtualizes visible rows with `ScrollArea::show_rows`.

Above `SYNC_MAX` (512) indexed files, candidate rebuilds and broad queries (`scan_len > SYNC_POOL_MAX`, 4096) run on a single persistent background worker (`wiki-complete`) fed by a latest-request mailbox that coalesces stale queries and frees replaced candidate indexes off the UI thread. Both client and worker keep a 16-entry prefix `pool_stack` so Backspace and narrowed follow-up keystrokes (`scan_len <= 4096`, when no rebuild is in flight) rank synchronously via `fuzzy_rank_scores` (skipping match-position backtracking) in 0 extra frames. When a broad query on a warm large index goes to the worker, the UI thread narrows the previous list (`keep_matching`) or falls back to O(log N) binary-searched `prefix_items` on frame 0 until the worker answers. After frame 1, when an editable Markdown note is open and the index scan is idle (`!indexer.partial()`) — or immediately when typing `[` or `#` — `WikiModel::prefetch` warms `cands`, cached `top_items` (50 items), and `#` `tags` silently on `wiki-complete` without calling `waker.wake()` (0 idle repaints). Once warm, `[[` or `Ctrl+Space` with an empty query clones `top_items` synchronously on the UI thread with `listing() == false`, and `#` tag completion reuses the prefetched `tags` without calling `Index::all_tags()`. Measured with `perf` profile (`cargo test -p iron-sheets-app-core --profile perf --lib wiki_ -- --ignored --nocapture --test-threads 1` and `cargo test -p iron-sheets --profile perf --test perf wiki_completion_cold_vs_prefetched_50k -- --nocapture --test-threads 1`):
- 5 000 candidates (`wiki_rank_time_at_5k_candidates`): first open 17.99 -> **15.29 ms** (backgrounded above 512 in the app), rank per query 491.4 -> **405.6 µs**, unchanged query 637 ns; 50 000 notes `refresh_cands` 42.8 -> **35.3 ms**.
- 50 000 candidates (`wiki_query_time_at_50k_candidates`): build 142.3 -> **41.7 ms**, O(1) empty query 49.9 µs, cold `"no"` 8.27 ms, pooled `"note_42"` 4.74 -> **2.70 ms**, 6-step `"pasted"` 2.45 -> **0.16 ms** total (15x faster).
- 1 000 000 synthetic files + 5 000 notes (`wiki_frame_time_at_1m_files`, `wiki_prefetch_1m_files`): cold `[[` UI-thread worst frame 60.6 µs (ready 1.79 -> **1.21 s**; index read lock 192.6 ms, build after lock 1.66 -> **1.35 s**) vs prefetched warm first `[[` **10.62 µs** synchronously in 0 extra frames (`prefetch bg` 1.82 -> **1.27 s**); `"[[P"` worst frame 42.8 µs and ready in 24.74 -> **2.16 ms (24 -> 3 frames)**, each subsequent key `"[[Pa"`..`"[[Pasted"` worst frame 8.9–13.6 µs and ready synchronously in **9.1–13.9 µs (2 -> 1 frame, 0 extra frames)**.
- 50 000 files on disk in the app harness (`wikilink_autocomplete_stays_fast_over_50k_files`, `wiki_completion_cold_vs_prefetched_50k`): worst harness step 226 -> 1.3 ms; cold first-`[[` ready after 54.84 ms (43 frames) -> **36.66 ms (27 frames)** vs prefetched first-`[[` ready on **frame 1 (0.87 ms, 0 extra frames)** without `"Listing files..."`.

### Virtual links

Module `vlinks` (off by default; [adr](adr/appcore-vlinks.md)). Dictionary build on the worker (perf profile, notes with
a title, an alias and two headings each, `cargo test -p iron-sheets-app-core --profile perf --lib vlinks_build_time --
--ignored --nocapture`): 2 000 notes 6.3 ms (6 000 names; 9.4 ms with headings, 10 000 names), 20 000 notes 78 ms
(60 000 names; 119 ms with headings, 100 000 names); matching a whole 106 KB text against those dictionaries 0.64-0.87 ms.
The UI thread only matches laid-out lines and blocks. Keystroke A/B on the 100 KB note with 2 005 more notes in the
workspace, Source view, perf profile, ten off/on pairs on a loaded machine (run-to-run noise +-0.3 ms): keystroke frame
median off 0.48 / 0.45 / 0.76 / 0.74 / 0.88 / 0.78 / 0.70 / 0.80 / 0.81 / 0.72 ms, on 0.48 / 0.79 / 0.78 / 0.86 / 0.81
/ 0.76 / 0.93 / 0.81 / 0.87 / 0.75 ms; median of the pairwise differences +0.025 ms; next frame 0.23-0.37 ms both
(per keystroke the module matches the edited line only). Preview of the same note scrolled through page by page from a
cold layout cache (111 pages, four pairs): total 127 / 119 / 152 / 130 ms off vs 133 / 146 / 165 / 130 ms on, per page
median 0.63-0.77 ms off vs 0.72-0.94 ms on, first frame 2.9-4.2 ms off vs 3.4-5.3 ms on (`cargo test -p iron-sheets
--profile perf --test perf vlinks -- --nocapture --test-threads 1`; a fifth pair, 142 vs 210 ms, ran while other
builds loaded the machine). A dictionary rebuilt with the same names (a save that changes no
name) is not swapped in, so the views keep their layouts.

Shorter-name fallback and names split by emphasis in the editor (2026-12-03): `decorate` of one uncached line, 2 005
names, release, before -> after (three runs after): a 137-byte line without markup 1.30 -> 1.02-1.13 µs (unchanged:
lines without `*`, `_`, `~`, `=` skip the highlighter), a 151-byte line with `**`, a code span and a link 1.36 ->
1.46-1.57 µs (the md highlighter runs on it once per line text) (`cargo test -p iron-sheets-app-core --release
vlinks_line_time -- --ignored --nocapture`); matching a whole 106 KB text 0.68-0.82 -> 0.72-0.80 ms. Keystroke A/B on
the 100 KB note (its paragraph lines have `**`), perf profile, two off/on pairs per run, before (one run) -> after (two
runs): keystroke frame median off 0.83 / 0.75 -> 0.71 / 0.71 / 0.72 / 0.73 ms, on 0.75 / 0.73 -> 0.73 / 0.74 / 0.76 /
0.57 ms; next frame 0.29-0.34 -> 0.24-0.31 ms; preview scroll-through on 152 / 172 -> 138 / 148 / 160 / 139 ms total
(off 129 / 123 -> 126 / 119 / 129 / 127 ms): within noise.

### Memory of a note full of links

A 4 MB note of 42 000 list lines with 169 480 links (wiki-links with alias and heading, Markdown links), perf profile, process RSS / peak RSS (`VmHWM`) after each step: harness up 34 / 34 MB, indexed 41 / 41 MB, open in Source 58 / 58 MB, Preview shown 141 / 206 MB, Preview scrolled to the end 141 / 206 MB (`cargo test -p iron-sheets --profile perf --test perf -- link_heavy_4m_memory --nocapture --test-threads 1`, Linux only). The 1.1 GB peak of an earlier test (`docs/notes/ux-pass-2026-11.md`) does not show any more; the preview parse is the peak (+148 MB over Source).

### Quick open while the first scan runs

While the index scans, a files query also ranks the notes the file tree has listed but the index does not hold yet (hint "not indexed"). The list of those notes is built once per index candidate generation and tree rows generation (one pass over the loaded tree, a hash set of the candidates' paths), so a keystroke ranks a cached list. Release build, 50 000 indexed notes with all 500 folders loaded in the tree (50 000 tree files), first query / keystrokes "no" ... "note 123": not scanning 30.6 / 11.2, 12.3, 13.0, 6.6, 2.2, 0.4 ms, scanning 26.0 / 10.9, 12.2, 12.7, 6.9, 2.6, 0.5 ms (one run, with the whole tree already indexed, so the "not indexed" list was empty; the list is capped at 5 000 notes, so early in a first scan a keystroke ranks at most 5 000 extra rows, about 1 ms by the 50 000-row figures above; `cargo test -p iron-sheets-app-core --release quick_open_while_scanning -- --ignored --nocapture`).

### Ctrl+D (select next occurrence)

The search is one `str::find` pass from the selection, jumping past a taken selection or a non-word match instead of restarting at the next character, so overlapping occurrences are found in O(text): 5 MB note, no other occurrence, best of 5: 0.55 ms (`cargo test -p iron-sheets-app-core --release select_next_time_on_a_5mb_note -- --ignored --nocapture`).

### Section-cached Markdown parse, chunked Typst highlighting

The preview's parse worker keeps the block list per top-level section and reparses only changed sections
(`IncrementalParser`, `docs/adr/md-parse-block-model.md`). Release, criterion, 96 KB GFM note, one character typed in
the middle, whole-note parse vs. cached refresh in the same run: without footnotes 2.30 -> 0.54 ms; with a footnote
every few sections there is no gain, such a note always takes the whole-note parse (2.46 vs. 2.50 ms, noise)
(`cargo bench -p iron-sheets-md --bench md_bench -- md/parse`; `parse_96kb_no_footnotes*`, `parse_96kb_gfm*`). Reusing
one inline builder per parse was tried and dropped: 2.31 vs. 2.46 ms and 2.40 vs. 2.30 ms in two runs, no consistent
gain. Typst keystroke highlighting edits a 2 KB chunk's own
syntax tree instead of one tree whose UTF-16 line table was recomputed to the end of the file
(`docs/adr/typst-incremental-highlighter.md`): 100 KB 133.5 -> 8.9 µs, 1 MB 1.77 ms -> 41.7 µs per keystroke
(`cargo bench -p iron-sheets-typst --bench typst_bench -- typst/highlight`). These hold for notes without syntax
errors; while the note has a diagnostic every keystroke parses the whole note again, as before. Two dock leaves on one note keep their own
code-block scroll, copy target and drag auto-scroll (kittest `md_preview::two_leaves_on_one_note_keep_their_own_code_scroll`).

### Tabs and split leaves

Per-leaf tab bar controls (`dock.rs`: `shift` / `unshift`, `Dock::pads`): each leaf's tabs start right after its own
controls instead of after the widest controls of any leaf (an "Open tabs" menu in one leaf, or a sidebar view docked in
the main area with no controls, used to push every other leaf's tabs right). While a tab is dragged over a tab bar a
line marks where it will land (`drop_slot`, egui_dock's own insert rule; `Dock::drop_marker`). Kittests
`tabs_dock::*`. Idle frame with 3 leaves and 60 tabs (perf profile, `dock_perf::dock_idle_frame_three_leaves_sixty_tabs`,
300 frames, three interleaved runs, before -> after): median 0.39 / 0.38 / 0.43 -> 0.41 / 0.45 / 0.42 ms; 100 KB note in
Split (`general::perf_typing_100k_split_view`, two runs): keystroke 1.07 / 1.01 -> 1.00 / 1.11 ms, idle 0.22 / 0.34 ->
0.26 / 0.26 ms: within this machine's noise.

Sideways scroll per tab (`PaneScroll::x` / `force_x` / `blocks_x`, `PdfView::x`, session `TabState::scroll_x`,
`preview_x`, `blocks_x`): the editor without wrapping, the PDF viewer and the Typst preview (zoomed), and wide tables and
code blocks in the Markdown preview keep their sideways position when switching tabs and after a restart. Kittests
`tabs_dock::a_zoomed_pdf_keeps_its_sideways_scroll_across_tab_switches_and_a_restart`,
`tabs_dock::unwrapped_editor_and_wide_preview_table_keep_their_sideways_scroll_after_a_restart`; limits
[issues/ui-hscroll-restore-limits.md](issues/ui-hscroll-restore-limits.md).

Dock layout export only on change (`Dock::layout_sig`, a hash of the dock's nodes and window geometry, replaces the
per-frame `Dock::export`): split of two leaves and a window, unit test `dock::tests::layout_sig_moves_with_every_exported_change` (test profile, mean of 20 000): export 106 ns -> sig 26 ns per frame, plus no `DockLayout` allocation; idle frame (perf profile, `general::perf_typing_100k_source_only` / `_split_view`, three interleaved runs, before -> after) Source 0.21 / 0.18 / 0.18 -> 0.17 / 0.21 / 0.21 ms, Split 0.24 / 0.24 / 0.21 -> 0.24 / 0.23 / 0.21 ms: below this machine's noise.

Two leaves on one note (reachable through history) share its note data and keep their own view: a board is parsed once
per edit for both leaves and its scroll, drag and editing stay per leaf (`kanban::Boards`), an image is decoded once
(per path), an Excalidraw drawing is rendered once and each leaf keeps its zoom, pan and zoom render, and the Markdown
preview's selection and context-menu line are per leaf (`TabView`). Board state per tab moved from egui's temp memory,
where it outlived closed tabs, to `kanban::Boards`, which drops a view once its tab is closed and a parse once no open tab
shows the note, so a hidden board tab keeps its card draft and is not parsed again on return. An image is decoded again
when its file changes on disk (version and modification time). Lane drag handles take their id from the leaf, so two leaves on one
board no longer clash. Kittests `kanban::two_leaves_on_one_board_share_its_parse_and_keep_their_own_scroll`,
`images::two_leaves_on_one_image_share_one_decode`,
`excalidraw::two_leaves_on_one_drawing_share_the_render_and_keep_their_own_zoom`,
`md_preview::two_leaves_on_one_note_keep_their_own_selection_and_context_line`. Frame cost (kittest timing loop, test
profile, 1000-card board, median of 5 x 100 frames, three runs, before -> after): one leaf 1.44 / 1.48 / 1.43 ->
1.33 / 1.44 / 1.59 ms, two leaves on two boards 2.40 / 2.40 / 2.39 -> 2.22 / 2.33 / 2.45 ms: within this machine's noise.

System fonts for monochrome symbols (colour fonts refused by their tables instead of skipping the emoji blocks by code point; `sysfont::tests::first_use_cost`, test profile, provider ready): a colour emoji no bundled font has 0.1-0.2 ms (tofu), `✔` `→` `♞` 0.0 ms with a glyph. Without the worker's emoji warm-up the first colour emoji took 132-478 ms in layout.

Typst pages above the texture side are tiled (`tiles::grid`, shared with the textures below): pages more than twice as long as their area allows on one side (long side² > 4 x area, e.g. 300 x 4000 pt) are capped at the area of one full-side texture (4096² px), 1.0 -> 3.7 px/pt; ordinary pages (A4) keep the old cap of 4096 px on the longer side (4.86 px/pt), so their memory is unchanged; a page within the side is one texture without a copy, a tiled page is copied once per tile.

Images, diagram zoom renders and browser pages above the texture side (`max_texture_side`, at most 4096 px) are drawn in tiles too (`crate::tiles`): the cap is now an area of one full-side texture (16 Mpx, 64 MB, the old worst case) instead of 4096 px per side, so an image file keeps its full resolution up to 16 Mpx (before: scaled to 4096 px on the longer side; a 5000 x 300 panorama is no longer shrunk), Mermaid and Excalidraw zoom renders go up to 16 384 px per side within 16 Mpx (before: 4096 px per side and 32 Mpx, which the side cap held to 16 Mpx anyway), and a browser page larger than the side is shown whole instead of cropped; each dirty patch of the page is cut at tile borders and uploads only the overlapping regions (`TextureHandle::set_partial` per tile). Tiles are cut on the worker thread that decoded or rendered the picture, one copy per tile, and an image within the side is one texture without a copy. Cutting an 8000 x 6000 `ColorImage` into 4 tiles: 31-35 ms on the worker (perf profile, five runs; the RGBA -> `ColorImage` conversion before it takes 133 ms; at most two full-size copies exist at a time; an image file that large is first scaled to 16 Mpx), uploads happen once when the tiles arrive, and an idle frame uploads nothing (kittest `images::an_image_wider_than_the_texture_side_is_drawn_whole_in_tiles`: 5000 x 300 PNG in 3 tiles of the harness's 2048 px side, 0 texture deltas and no repaint request when idle; `cargo test -p iron-sheets-ui-egui --no-default-features --features wayland --profile perf --lib tiles::tests::split_8000x6000 -- --ignored --nocapture`).

Cost against the old single-row tab strip (100 KB note, test profile, medians of two runs): keystroke Source 1.00 -> 1.05 ms, Split 1.62 -> 1.63 ms; idle frame Source 0.31 -> 0.35 ms, Split 0.43 -> 0.42 ms; release first frame 82.0 -> 84.3 ms; idle with a window open: 1 CPU tick in 5 s.

Position memory per file (`Tabs::spots`, `tabs::Spot`; at most 2000 paths, then the map starts over): leaving a note
records the caret, the editor's pixel offset and the source line at the top of the editor and of the preview (from
each pane's `ScrollMap`); showing it again without a line, heading or page target sets the caret and pixel offset at
once and then, for up to 120 frames in which a pane has its line map (a Typst note may wait for its compile) and only
until the first wheel, key, click or text input after the one that navigated (the mouse Back button's own press does
not cancel it), scrolls each pane to its line again whenever the line map moves it (images and embeds above loading). No repaint is requested unless a pane is
off its line, so an idle tab stays at zero repaints. PDFs keep scroll offset and zoom per path (`PdfPreview::spots`); a
second PDF in the same tab used to inherit the first one's scroll. Kittests `scroll_memory::*` (Markdown in Source, Split,
Preview and Typst in Split, Preview: link back, Back and the mouse Back button within 1.5 lines of where the note was
left) and
`pdf::each_pdf_reopens_at_the_page_it_was_left_on`.

Scrolling up through a long note no longer stalls: when paragraphs above the view got their real heights, the editor
anchored the view with a forced offset, and a pane kept re-applying that force every frame as long as the user's wheel
or scroll bar drag moved away from it (the thumb moved, the text stood still, and on release the view jumped back).
A pane now carries a force into the next frame only when last frame's scroll range cut it short, and a wheel or drag
on top of a force counts as a user scroll. Kittests `scroll_up::*` (wheel and scroll bar drag upward from the end of
a 400-section note with long wrapped paragraphs, headings and code blocks, Source and Split). Cost, 1 MB note, perf
profile, one run each, before -> after: scroll step median 1.07 -> 0.75 ms, p90 3.20 -> 1.86 ms, 256 steps 145 ->
122 ms (`bignote_perf::bignote_1m`; same work, the difference is noise).

### Sidebar views as dock tabs

Every sidebar view (Files, Search, Outline, Links, Symbols, Git, Calendar, Plugins) can be dragged by its strip icon
or its tab into the main dock (a leaf's outer quarter left/right/bottom splits, the middle joins its tabs) and back
into the sidebar, where views stack as tabs and split. A sidebar with one view has no tab bar and the strip switches
it in place, as before. Ctrl+B hides only the sidebar; view shortcuts find a view wherever it is docked. The sidebar
layout is saved with the session (`DockLayout::sidebar`; old sessions get one sidebar view). Decision:
`adr/ui-sidebar-dock.md`, limits: `issues/ui-sidebar-dock-limits.md`, kittests `sidepane_dock::*`. Cost, perf profile,
HEAD vs this change, two interleaved runs, medians: 100 KB Source keystroke 0.88 0.84 / 0.77 0.46 ms, idle 0.27 0.19
/ 0.23 0.19 ms; 100 KB Split keystroke 1.06 0.56 / 1.03 0.54 ms, idle 0.26 0.22 / 0.33 0.22 ms
(`general::perf_typing_100k_source_only`, `general::perf_typing_100k_split_view`): within noise; the default sidebar
draws its one view directly, without a dock area.

### Live preview

Cost, 100 KB note, test profile, medians of two runs, Source -> Live: keystroke frame 0.61 / 0.66 -> 0.69 / 0.64 ms, caret down a line 0.41 / 0.47 -> 0.43 / 0.46 ms (p90 0.47 / 0.66 -> 0.72 / 0.61 ms), idle frame 0.35 / 0.34 -> 0.35 / 0.35 ms (`cargo test -p iron-sheets --test perf -- general::perf_typing_100k_source_only general::perf_typing_100k_live --nocapture --test-threads 1`). Blocks (release build, two runs, before -> after): 100 KB note of 700 sections each with a formula, a fence and a task (10 000 lines): keystroke frame 0.28 / 0.28 -> 0.66 / 0.43 ms (the blocks are found anew per edit, about 90 µs for these 10 000 lines), caret down through the blocks 0.23 / 0.23 -> 0.27 / 0.26 ms, idle frame 0.13 / 0.13 -> 0.14 / 0.14 ms; the usual 100 KB note in Live 0.33 / 0.33 -> 0.39 / 0.36 ms per keystroke; Source 0.32 / 0.32 -> 0.37 / 0.33 ms and Split 0.38 / 0.38 -> 0.41 / 0.43 ms per keystroke (run-to-run noise of this size), idle frames unchanged (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_blocks_live general::perf_typing_100k_live general::perf_typing_100k_source_only general::perf_typing_100k_split_view --nocapture --test-threads 1`). Tables, task clicks and callouts (release build, the two test binaries run in turn three times on the same machine, medians of the three runs' medians, before -> after): 100 KB note of 569 sections each with a 4-row table (typing lands in a table, which then shows its source): keystroke frame 0.44 -> 0.54 ms (p90 0.52 -> 0.65 ms; `live::blocks` finds the tables per edit, 59 -> 92 µs for these 9 700 lines, and hashes each table's text as the key of its grid), caret down through the tables 0.32 -> 0.35 ms (p90 0.42 -> 0.53 ms; each table it leaves gets its grid back), idle frame 0.14 -> 0.16 ms (grid lines and cell galleys instead of text rows), no repaints while idle; the usual 100 KB note 0.45 -> 0.47 ms per keystroke, idle 0.16 -> 0.16 ms; the blocks note 0.52 -> 0.53 ms, idle 0.14 -> 0.14 ms (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_tables_live general::perf_typing_100k_live general::perf_typing_100k_blocks_live --nocapture --test-threads 1`). Editing in cells (release build, one run each, before = the table turned to source on entry -> after = the grid stays, a grid made anew per keystroke for the edited table): caret in a cell of a table in the middle of that tables note: keystroke frame 0.75 -> 0.77 ms (p90 1.06 -> 0.90 ms), Tab between cells 0.75 -> 0.38 ms (p90 0.93 -> 0.93 ms; before, Tab typed spaces), caret down 0.50 -> 0.36 ms, idle frame 0.16 -> 0.16 ms, no repaints while idle; the tables note with the caret at its middle 0.78 -> 0.85 ms (p90 0.93 -> 0.94 ms) (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_in_a_table_cell_live general::perf_typing_100k_tables_live --nocapture --test-threads 1`).

Inline math and front matter in Live (Live v3 G4/G5, merged 2026-12-01). Perf profile, keystroke frame medians of three interleaved runs, before -> after: the usual 100 KB note 0.96 / 0.82 / 0.64 -> 1.03 / 0.83 / 0.89 ms, the 100 KB math note (2 700 inline formulas) 0.80 / 0.73 / 0.53 -> 0.92 / 0.83 / 0.63 ms; caret down and idle frames unchanged within noise (idle 0.14-0.20 ms both) (`general::perf_typing_100k_live`, `general::perf_typing_100k_math_live`, binaries run directly). About +0.1 ms per keystroke: finding and hashing the formulas per edit.

Live keystroke path (blocks per edit, tables, 2026-12-02). Blocks are found again only around an edit (md `live::Scanner`; `docs/adr/md-live-marks-and-blocks.md`): release, median of 200 edits, a note dense with blocks (a formula, a fence, a table and a task per section): 100 KB (12 800 lines) 323 µs -> 7.8 µs, 1 MB (126 000 lines) 2.80 ms -> 51 µs (the rest is walking the highlighter's line list to the restart point) (`cargo test -p iron-sheets-md --release --lib bench_blocks_per_edit -- --ignored --nocapture`). Tables: a look is built from the previous one, rows are styled and measured only near the view, a changed column width re-wraps the near cells from their galleys. Perf profile, keystroke frame medians, before (three runs) -> after (three runs), binaries run in turn on a shared machine: typing in a cell of a 200-row table (`perf_typing_in_a_200_row_table_live`, new) 6.34 / 6.48 / 6.70 -> 1.12 / 1.36 / 1.55 ms (p90 6.71-7.31 -> 1.34-2.30 ms), Tab between its cells 0.86-0.98 -> 0.58-0.82 ms, caret into / out of it 0.62 / 0.62 / 0.64 -> 0.68 / 0.68 / 0.75 ms median but max 3.9-4.6 -> 1.4-1.5 ms (the first entry built the whole grid), idle 0.26-0.27 -> 0.27 ms; the 100 KB tables note typing 1.22-1.42 -> 1.07-1.13 ms, in a cell 1.16-1.30 -> 0.97-1.06 ms; the usual 100 KB note 0.50-0.95 -> 0.54-0.84 ms, the 100 KB blocks note 0.61-0.97 -> 0.50-0.82 ms, the 1 MB note (`perf_typing_1m_live`, new) 0.46-0.85 -> 0.59-0.91 ms, the 100 KB math note 0.76-0.95 -> 0.35-0.73 ms: for the notes without big tables the saving (0.3 ms at 100 KB, 2.7 ms at 1 MB of dense blocks; these notes have fewer blocks per line) is inside this machine's run-to-run noise. Idle frames unchanged (0.16-0.30 ms both). (`cargo test -p iron-sheets --profile perf --test perf -- general::perf_typing_100k_live general::perf_typing_100k_blocks_live general::perf_typing_1m_live general::perf_typing_in_a_200_row_table_live general::perf_typing_100k_tables_live general::perf_typing_100k_in_a_table_cell_live general::perf_typing_100k_math_live --nocapture --test-threads 1`.)

Also in Live: a formula in a heading renders at the heading's size; `<kbd>` gets a keycap border; a long line cut into chunks shows its whole source when the caret is on it; dragging a table row or column grip near the pane's top or bottom edge scrolls the pane (drop anywhere in a long table); "Insert table" in the command palette inserts a 3-column table (header and one row) on its own lines with the caret in the first cell.

Live tables and paste (2026-12-08). Double and triple clicks are clamped to the cell under the pointer (setting "Double-click on a table opens its source", off); a selection in a cell no longer paints a sliver at the table's left edge (selections are not painted on concealed units); a table is fitted to the pane minus its two buttons (`2 * interact_size.y + 8`), and the buttons are clamped into the pane when the minimum column widths still overflow; Shift+Up / Down in a cell lands in the cell above / below, so the block of cells can be cleared (it used to land in the concealed row and Delete joined the rows). A table or embed box on the last line: Down or a click below adds one `\n` (an edit, undoable). Paste: `iron_sheets_md::html_to_markdown` is a small pure-Rust HTML reader (no new crate: the existing tag parser and entity table of `md::html`), the clipboard's HTML comes from arboard (`os_clip::html`, already a dependency) only when a paste arrives; `md::table::tsv_of_gfm`, `md::paste_on_line`. Tests: `tables_batch::*` (kittest), md `from_html` unit tests, `table::a_pasted_gfm_table_turns_into_tab_separated_cells`, `edit::block_markdown_pasted_after_text_starts_its_own_line`. Nothing new runs on the keystroke or idle frame path except a focus check and an event scan for Paste per editor frame.

### Themes and snippets

Themes v2 (every colour token themeable, two-variant files, snippets, hot reload; [themes.md](themes.md)). Rebuild of the theme after a settings change (`Theme::refresh` with a new `settings_gen`, Sepia chosen: effective config, three `ThemeModel`s, egui styles), dev profile (deps optimised, own code opt-level 1), mean of 40, old and new test binaries run in turn three times: 0.009 / 0.009 / 0.012 -> 0.034 / 0.032 / 0.033 ms (group keys are expanded and every layer stacked per variant, a few small map allocations); it runs only when a setting or a theme file changes, never in an idle frame or on a keystroke. Startup without a theme or snippet (harness creation and first frame, best of 5): 8.8 / 8.8 / 8.3 -> 8.4 / 8.4 / 8.2 ms, unchanged within noise; no file or folder is read for themes then, and no watcher is started (`cargo test -p iron-sheets --test it themes::theme_rebuild_and_startup_timing -- --nocapture`).

Theme and dark mode are two settings (Settings > Appearance > Theme and > Dark mode; config `theme_file` and `theme`): a theme never switches the mode, and a one-variant theme file gets its other variant derived at parse time (`core::themes::flip_lightness`, HSL lightness mirrored with a 1.2 gamma push; the built-ins pass the contrast test in both variants, `theme_model::tests::builtin_themes_meet_contrast`). The derivation runs once per theme load on the loader thread, never per frame. Old configs that chose a one-variant theme migrate to that theme's mode (`themes_rev`). Screenshots: `themes::every_theme_has_a_light_and_a_dark_variant` (`theme_{default,sepia,fjord}_{light,dark}.png`).

### Editable embeds

Cost (release, 100 KB note, before -> after): keystroke frame Live 0.40 -> 0.40 / 0.38 ms (p90 0.50 -> 0.49 / 0.43), Source 0.35 -> 0.43 / 0.38 ms (p90 0.48 -> 0.61 / 0.55: Source now finds the embed lines per edit, as Live does), caret down and idle frames unchanged (0.21 -> 0.23 ms, 0.15 -> 0.16 ms); 100 KB note with 20 embeds, 5 on the first screen, Live: open 0.36 ms (2 frames, notes read in the background), typing in a box 0.32 ms (p90 0.41), caret out of / into a box 0.20 / 0.20 ms (p90 0.24 / 0.26), idle frame 0.19 ms, no repaints while idle (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_live general::perf_typing_100k_source_only general::perf_typing_in_an_embed_100k_live --nocapture --test-threads 1`).

### Folding embeds and embed sizes

Every embed has a fold triangle at the left of its title row: note embeds, `.typ` source embeds and PDF / Typst page embeds, in the preview and in the Source and Live boxes. Folded, the embed is its title row only (nothing is laid out, loaded or rendered for its body); the triangle unfolds it. Setting "Embeds: Collapsed" makes every embed start folded in both panes (before, only the preview folded). The state lasts for the session: the editor keeps it per tab and embed, the preview per note and embed block; the two panes fold separately (limits: [issues/uiegui-embed-fold-limits.md](issues/uiegui-embed-fold-limits.md)). Folding changes only the embed's own height, so content above it stays where it is (editor: the height goes through the box's look like any other height change; preview: `rebuild_heights` re-measures only the toggled block), and the scroll-sync maps see a short block. A fold inside an embed re-lays out the note's embed blocks once.

Page embeds (`![[x.pdf]]`, `![[Doc.typ#page=2]]`) have a title row in the preview too, like the editor boxes: "» Doc.typ › Page 2 of 3" (the page count when the file is loaded; an out-of-range `#page=` shows the clamped page in both panes). A plain click on it does nothing; Ctrl+click opens the file at that page, Ctrl+Shift+click or a middle click in a new tab (`ctrl_open`, as on the page itself).

Settings > Preview > Embeds & hover:
- "Maximum embed height (rows)" (default 40, 4-400): the editor boxes' cap (it was a constant of 40 rows), and now also the preview's: a note embed there stops after that many rows of body text (`rows × 1.25 × body size`) and ends with "Show more in the note". Before, the preview stopped at a fixed 420 px; at the default it now goes to about 750 px, close to the editor box, so split view lines up better.
- "Page embed width (% of pane)" (default 100, 10-100, with `pdf-view`): the widest a page embed may be. Pages still show at their natural size when that is smaller.
- "Default page embed height (px, 0 = natural)" (default 0, with `pdf-view`): the height of a page embed without its own size. A `#height=` fragment, and in the preview and the editor boxes a `|WxH` / `|W` size, wins. While the page loads its placeholder has that height (the placeholder clamp went from 480 to 4000 px).

The two page settings apply to `![[…]]` page embeds, not to `![](x.pdf)` image syntax. Old configs load with the defaults (`embed_size_options_default_and_roundtrip`). The settings are part of the preview's embed cache key, so changing one re-lays out the embeds only.

Cost, perf profile, `preview_perf::preview_media_note_ui_thread` (a note with 20 images and 5 note embeds, 600 frames), three interleaved runs before -> after: UI thread total 162.6 / 126.4 / 128.2 -> 125.3 / 127.6 / 128.4 ms (about 0.21 ms a frame both; max frame 1.7-2.1 -> 1.5-1.9 ms): unchanged within noise. The per-frame additions are one egui memory read and one hit area per editor box on screen, and a few XORs in the preview's embed key. `general::perf_typing_in_an_embed_100k_live` panics before and after this change on this machine (no glyph for U+2610 in the test's fonts), so the Live keystroke / idle numbers with embeds were not re-measured. Tests: `embeds::every_embed_folds_to_its_title_row_and_back_in_each_view`, `embeds::collapsed_mode_starts_every_pane_folded`, `embeds::size_settings_change_the_embed_boxes`, `embeds::a_preview_page_embed_has_a_title_row_that_opens_on_ctrl_click`.

### Preview media off the UI thread

Image headers are read by one prober thread (layout waits for it at most 2 ms per frame, so a header in the page cache
is still final at once), embedded notes are stat'ed, read and parsed by the `EmbedCache` worker (a "loading" row until the
first parse, the last parse while a newer one runs), and Excalidraw existence comes from the same stat instead of
`is_file`. The code highlighting cache evicts the least recently used blocks by weight instead of dropping all of them.
Perf profile, a note with 20 images, 5 embeds of 100 KB notes that are not open and a 50 KB code block, 600 frames from
opening it in Preview (3 runs each, before -> after): longest frame 13.9 / 11.5 / 13.5 -> 5.0 / 2.0 / 3.6 ms, frames
over 8 ms 3 / 4 / 2 -> 0 / 0 / 0, UI thread over all 600 frames 363 / 363 / 355 -> 259 / 273 / 268 ms
(`cargo test -p iron-sheets --profile perf --test perf -- preview_media_note --nocapture --test-threads 1`).

### Editor engine

Release build, median (p90), 60 keystrokes in the middle of the note (before S8 = `editor_engine = own` on the previous main, after = this tree; `BIGNOTE_QUICK=1`):

|note|keystroke|scroll step|open to shown|
|-|-|-|-|
|1 MB|0.39 (0.89) -> 0.45 (0.92) ms|0.57 -> 0.56 ms|57.6 -> 58.5 ms|
|5 MB|1.00 (1.08) -> 0.89 (0.99) ms|1.30 -> 1.06 ms|257 -> 259 ms|
|100 KB (120 keystrokes)|0.28 -> 0.29 ms| | |

One run each; the differences are within run-to-run noise (process RSS after opening 5 MB 216 -> 212 MB).

Status bar line/column from the document's line index instead of a scan up to the caret (perf profile, 3 runs each, medians, before -> after): 5 MB keystroke 0.85 / 0.89 / 0.87 -> 0.52 / 0.56 / 0.52 ms, the frame after it 0.46 / 0.46 / 0.45 -> 0.22 / 0.23 / 0.23 ms, idle 0.23 -> 0.20 ms; 100 KB unchanged (keystroke 0.40 -> 0.38-0.42 ms) (`BIGNOTE_AB_KB=5120 cargo test --profile perf -p iron-sheets --test perf -- bignote_perf::keystroke_big bignote_perf::keystroke_100k --include-ignored --nocapture --test-threads 1`).

Resize, memory, Split typing (release, `--test perf`, two runs each, before -> after): a 40 px window resize frame at 100 KB Split 3.04 / 3.13 -> 1.66 / 1.53 ms and at 1 MB Source 6.49 / 6.15 -> 2.22 / 2.25 ms (only the view is laid out again, the rest is re-estimated in idle passes); process RSS with a 5 MB note open 212 -> 80 MB and after typing 226 -> 99 MB (the background prefetch keeps a parse only for notes up to about 550 KB); keystroke at 100 KB Split 0.58 / 0.71 -> 0.37 / 0.40 ms (the preview parse is debounced 150 ms, the previous render stays visible).

Before S8, the A/B against the removed `TextEdit` editor (median): keystroke 10 KB 0.62 -> 0.35 ms, 100 KB 0.60 -> 0.35 ms, 1 MB 2.84 -> 0.52 ms, 5 MB 16.6 -> 1.1 ms, 20 MB 54 -> 4.3 ms; scroll step 1 MB 3.2 -> 0.48 ms, 20 MB 69 -> 4.1 ms; process RSS after opening 20 MB 285 -> 165 MB; idle frames asking for an immediate repaint in 3 s 180 -> 0 of 180. Start-up to the first frame is unchanged (3.4 ms, nothing of the editor runs before it). Reproduce: `cargo test --profile perf -p iron-sheets --test perf -- bignote_perf:: --nocapture --test-threads 1` (`--ignored` adds 20 MB, `keystroke_big` and `own_with_accesskit`).

Removing the second editor (S8): 2939 lines deleted and 562 added in 25 code and test files (`crates/ui-egui/src`: 1957 deleted, 251 added: the `TextEdit` path, its undo cap and char/byte conversions, the whole-note galley mode of the layout cache with its patching, the per-tab engine latch, the legacy-only editing keys in `features.rs`, the galley find painter and gutter row table; the tests that compared both editors); a clean dev build of `iron-sheets-ui-egui` took 8.9 s before and 8.7 s after (median of 3, `cargo build -p iron-sheets-ui-egui --features wayland` after `cargo clean -p iron-sheets-ui-egui`, dependencies built).

Multiple carets (S9, release, `--test perf`, median, one run each): keystroke with one caret at 100 KB 0.43 -> 0.43 / 0.41 ms and at 1 MB 0.47 -> 0.45 ms (before -> after S9, two after runs at 100 KB); with 20 carets on screen 0.67 ms and with 200 carets spread through a 100 KB note 1.40 ms per keystroke (one transaction and one relayout of the changed lines per key, `bignote_perf::keystroke_carets_100k`).

Editor view fixes (U17): the selection-highlighted copy of a unit galley is kept between frames (keyed by the unit galley, the selected byte ranges and the colours) instead of being made every frame; squiggles are a wave painted after the text; an IME preedit is laid out in the caret's unit with its syntax colours. 1 MB note, Source, perf profile, binaries run in turn (before / after, three pairs, medians): idle frame with a 6 KB selection on screen 0.17 / 0.16 / 0.17 -> 0.16 / 0.15 / 0.15 ms, idle frame without one 0.15 -> 0.15 ms, keystroke frame 0.39 / 0.45 / 0.37 -> 0.42 / 0.40 / 0.39 ms, the frame after it 0.27 / 0.23 / 0.24 -> 0.25 / 0.27 / 0.24 ms (keystroke changes within noise). `cargo test -p iron-sheets --profile perf --test perf -- editor_perf::editor_1mb_idle_with_selection editor_perf::editor_1mb_source --nocapture --test-threads 1`.

Find in note off the UI thread (U13): the find bar no longer rescans the note on the UI thread; a worker scans per (version, query, options) and the bar shows the previous matches until it answers. 1 MB note, Source, find bar open on `ipsum` (3 379 matches), 30 keystrokes, perf profile, medians of three runs each, before -> after: the frame after a keystroke (where the rescan ran) 1.22 / 1.34 / 1.22 -> 0.62 / 0.61 / 0.58 ms, the keystroke frame 1.23 / 1.21 / 1.25 -> 1.13 / 1.14 / 1.11 ms (the same note with the bar closed: 0.89 and 0.37 ms; what remains is the copy of the text for the job and the match painting). `cargo test -p iron-sheets --profile perf --test perf -- editor_perf::editor_1mb_typing_with_find_open --nocapture --test-threads 1`.

Highlighter on hostile lines: an emphasis closer search shares the line's memo of backtick runs without a closer (by length, valid from the run that found none) with the code span rule, and treats runs of 64 or more backticks as literal, as the code span rule does. One 80 KB line of nine unclosed emphasis openers followed by backtick runs of 1 to 399 backticks: 185 ms -> 7.3 ms; 20 KB of alternating backticks and `*`: 0.5 -> 0.5 ms (unchanged; dev profile, one run each, `cargo test -p iron-sheets-md --test it unmatched_backtick -- --nocapture`).

### Opening big notes (performance pass R8)

Perf profile, binaries run directly, 3 runs each, before -> after (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_open_breakdown_large bignote_perf::bignote_5m --nocapture --test-threads 1`). The heaviest frame while a note opens is the one in which it arrives from the background loader; it used to build the note's line index (status bar line/column) on the UI thread, which the loader now does along with the word counts (memchr: 2.6 -> 1.2 ms for the 5 MB note's 175 501 lines).

|note, view|heaviest frame while opening|
|-|-|
|5 MB Source|16.1 / 19.2 / 18.9 -> 14.5 / 13.2 / 13.2 ms|
|5 MB Live|15.5 / 15.5 / 15.5 -> 11.3 / 11.1 / 11.5 ms|
|5 MB Preview|4.5 / 4.5 / 4.5 -> 1.3 / 1.4 / 1.3 ms|
|1 MB Source|6.9 / 7.3 / 5.7 -> 4.8 / 5.2 / 5.3 ms|
|1 MB Preview|1.41 / 1.42 / 1.33 -> 0.72 / 0.61 / 0.64 ms|
|5 MB Source (`bignote_5m`)|21.2 / 20.1 / 19.7 -> 18.2 / 17.9 / 17.8 ms|

Unchanged (same runs): keystroke at 100 KB Source 0.41 / 0.43 / 0.39 -> 0.42 / 0.39 / 0.39 ms, Split 0.68 / 0.52 / 0.44 -> 0.44 / 0.43 / 0.44 ms, Live 0.48 / 0.39 / 0.42 -> 0.41 / 0.39 / 0.43 ms; at 5 MB 1.08 / 1.03 / 1.04 -> 1.06 / 1.00 / 1.04 ms; idle frames 0.16-0.20 ms; startup to the first frame (release, 3000-note workspace) 72-79 ms, of which about 3 ms after `App::new` (the rest is window and GL setup before eframe calls the app); fuzzy ranking of 2000 paths 0.05 ms, full-text search over 2000 notes 8.3-8.8 ms (`iron-sheets-core` `bench::`).

What is left in the 5 MB Source open frame (about 13 ms): one placeholder per line for the whole note (`LineCache::build`, 6.5-8 ms for 175 500 units, about 35 ns each, spread over the line split, char count, placeholder lookup and three vectors: no single part dominates), their y positions (1.7 ms) and laying out the visible lines (1.2-1.4 ms). Tried and dropped: caching each placeholder's metrics next to it (no measurable change).

Split view, the frame in which a re-parse lands after an edit in a 1 MB note (`preview_perf::preview_1mb_split`, "after-edit frames"), before -> after the preview code was split into phases (commit 6e975d4), 8 interleaved runs of the two builds: 1.74 / 1.80 / 1.81 / 1.72 / 1.74 / 1.81 / 1.79 / 1.72 -> 1.85 / 1.90 / 1.84 / 1.87 / 1.87 / 1.84 / 1.83 / 1.95 ms: about 0.1 ms (6 %) slower, with the same work done (block heights 0.45 ms, scroll map 0.40 ms, layout 0.16 ms, taking the parse 0.11 ms). Marking the phase functions `#[inline]` did not measurably change it (5 interleaved runs, within noise), so it is left as it is.

Split view keeps tall blocks and embeds aligned: the preview maps each block over its own source lines only (no share of the blank lines around tall blocks any more, ADR ui-preview-markdown-pipeline). With the editor's box top at the viewport top, the preview's box top was off by 138.6 px for a 673 px Typst page embed and 41.6 px for a 202 px note embed (measured from the embed line's top), now 13.8 / 13.0 px (the editor's text row above its box, [issues/ui-split-sync-embed-text-row.md](issues/ui-split-sync-embed-text-row.md)); a Mermaid fence and a `$$` block were and stay 0 px, at the box top and at mid-box (`scroll_align::split_view_keeps_tall_blocks_and_embeds_aligned`). Cost: the map loop does less work; `preview_perf::preview_1mb_split`, 4 interleaved runs before -> after, perf profile: steady frame median 0.21 -> 0.21 ms, wheel median 0.40-0.41 -> 0.40-0.41 ms, keystroke (edit frame) median 0.85-0.95 -> 0.91-1.08 ms, after-edit frames median 2.04-2.14 -> 1.90-2.13 ms: within noise. Trade-off: a tall block over one source line now moves the preview by its height per editor row (tall-block trace in `render::scroll_sync_smoothness_report`: follower/driver step ratio 18.75, the limit went from 12 to 25).

Editor layout of a fresh 5 MB note (164 000 units), perf profile, `editor::paragraphs::tests::open_5mb_breakdown` (ignored test; run with `--ignored --nocapture`): about 9 ms in all, of which the line split 1.6 ms, the placeholder per unit 4.2 ms, the copy of the text into the layout job 1.1 ms, the unit tops 1.5 ms. A direct-indexed placeholder cache for short units (instead of the hash map, with the unit's `Info`) measured no gain and was dropped; building placeholders lazily would restructure `LineCache` for a few ms on a 5 MB note (the Doherty threshold is 400 ms), so it is not done.

### Preview caret and long literal code

"Show cursor in preview" takes the caret's line and the block's source range from the doc's line index instead of
counting newlines in the text. Idle preview frame of a 1 MB note in Preview mode with the caret near its end (perf
profile, `preview_perf::preview_caret_1mb`, two runs, medians of 60 frames, caret off / on): before 0.27 / 1.33 and
0.18 / 1.38 ms, after 0.18 / 0.18 and 0.18 / 0.18 ms.

Literal code (the editor font ligates, "Ligatures in code" off) above 8 KB used plain Monospace; it now stays in the
editor font, laid out unsplit, and `paint_code` paints the lines in the clip rect as split per-line galleys. Layout of
the block when the note opens, ASCII art with `->`/`=>`/`<==` (`preview_perf::preview_long_literal_code`, median of 5
opens, two runs): 15 KB 0.09 / 0.10 -> 0.17 / 0.18 ms, 104 KB 0.45 / 0.44 -> 0.56 / 0.57 ms (the editor font shapes
more slowly than DejaVu Sans Mono; splitting the whole block was about 30 ms at 104 KB); steady frame with the block on
screen (the per-line galleys come from egui's galley cache) 0.14-0.16 -> 0.19 ms median.

### Index start, non-note reconcile and folder notes

The indexer no longer sleeps a fixed 30 ms before its first scan: it waits for `Indexer::start_now`, which the frontend calls when frame 3 is out, or at most `index_start_timeout` (1 s in the binary, 0 in tests). Headless harness with the binary's settings, 20 000 notes in 200 folders, from harness creation to `IndexStatus::scanning == false`, perf profile, old and new binaries run in turn three times: cold 90.9 / 104.5 / 89.6 -> 65.7 / 63.2 / 57.5 ms, warm (index cache) 69.3 / 86.8 / 70.6 -> 47.5 / 52.6 / 45.2 ms; frames while indexing unchanged (median 0.19-0.22 -> 0.20-0.25 ms, max 1.1-3.7 -> 1.4-3.8 ms); first frame unchanged (median 4.3-4.9 -> 4.1-4.5 ms) (`cargo test -p iron-sheets --profile perf --test perf -- general::startup_ --nocapture --test-threads 1`). The harness runs frames back to back, so frame 3 comes after a few ms; in a window with vsync it comes after about 33 ms, close to the old fixed delay, but never before the first frames are out.

Reconciling non-notes when every note is unchanged (an offline bulk add of 20 000 images to a 200-note workspace, warm start) now writes in sections of 1024 instead of one write: longest stretch a reader could not get the index lock 7.9 / 8.8 / 8.0 -> 2.6 / 3.1 / 2.0 ms, which is the level of plain hydration of the same index (the next, unchanged start: 1.5-6.0 ms with this box's noise); the scan finishes later because of the gaps between sections, 14-16 -> 26-55 ms, off the UI thread (`cargo test -p iron-sheets-core --profile perf --test it -- offline_bulk --ignored --nocapture --test-threads 1`).

Folder notes of folders that are not loaded come from the index (`Index::folder_note`, a `by_stem` lookup) instead of a background read of the hovered folder, so no folder is read just to find its note. The tree caches the answer per folder row and asks again only when the index generation changes. A folder that has a folder note shows its name underlined, so it can be told apart from a plain folder.

### Workspace search, daily notes, saves and presence off the UI thread

Regular expressions in workspace search (`.*` toggle beside Match case and Whole word; unlike them it is saved
in the config, `search_regex`, as the find bar's toggle is in `find_regex`): the `regex` crate (already linked through app-core) with 1 MiB program and DFA limits, `^`/`$` per line, case
and whole-word toggles apply to each match; a pattern that does not compile shows its error under the field (red
outline) and no search runs; the pattern is compiled and the search runs on the same background thread as plain text (a crash in that thread ends the search with "Search failed: …" instead of a stuck "..."); matches never start on the line break of a CRLF file. Find in note also works in
the rendered Markdown preview (count, marks, current match scrolled into view, replace off) and marks matches in the
split preview; limits in [issues/uiegui-find-in-preview.md](issues/uiegui-find-in-preview.md). The marks of each galley are computed once per (galley, query) and only rows inside the clip are painted: 5000-line code block in Preview, query `e` (40 000 matches), perf profile, three runs, before -> after: idle frame 740 / 717 / 681 -> 0.90 / 0.53 / 0.55 ms, scrolling 728 / 836 / 696 -> 0.81 / 0.61 / 0.63 ms (no find: 0.36 ms). `cargo test -p iron-sheets --profile perf --test perf -- preview_perf::find_in_preview_5000_line_code_block --nocapture --test-threads 1`. Dragging a file over
the editor shows the link to insert as faint text at the drop point (laid out like an IME preedit in that line
only); limits in [issues/uiegui-drop-ghost.md](issues/uiegui-drop-ghost.md).

Search start with unsaved notes takes `Doc::shared_text` snapshots (`Arc<str>`, cached per version) instead of cloning
each dirty text: 10 open notes with 1 MB of unsaved text each, `SearchModel::start` on the UI thread, before ->
after: every start 2.1-4.5 ms -> first start after an edit 4.1 ms (one copy, as before), later starts 0.02-0.05 ms
(`cargo test -p iron-sheets-app-core --lib bench_start_with -- --ignored --nocapture`, test profile, one run each).
The search itself shares one `Arc<Path>` per file among its hits and reads notes under 64 KiB without a `stat` into a
buffer that reserves 64 KiB: 20 000 synthetic 4 KB notes on tmpfs, best of 5, old and new binaries run in turn three
times: 390 000 hits 99.1 / 100.6 / 101.0 -> 73.2 / 77.5 / 76.5 ms, no hits 33.9 / 34.7 / 35.0 -> 28.0 / 28.1 / 28.7 ms,
200 hits 0.2 -> 0.2 ms (`cargo test -p iron-sheets-core --test it bench_search_20k -- --ignored --nocapture`).
Without the 64 KiB reserve the no-stat read was slower than before (37 -> 41 ms): `read_to_end` without a size hint
starts an empty buffer with 32-byte probe reads.

Opening a daily note (check, template read, folder and file creation) runs on a worker; the tab opens through the
prefetch once it reports back. A save worker that cannot start is reported as a failed save (the note stays dirty and
autosave retries) instead of writing on the UI thread. A peer's presence flood is coalesced in the transport: one event
and one UI wake-up until the UI takes the newest presence (200 presence frames back to back: 1 event, 1 wake-up).

### Changes on disk, followed links and typing in big notes

Perf profile, test binary `perf`, 3 runs each, before -> after. "Before" is the same test with the code path the app
used until now (the synchronous `DocStore::reload` and a fresh state without the link prefetch).

A file event for an open note read the note on the UI thread and the next frame rebuilt its line index. Now the
prefetch worker reads it and computes the line starts and counts (`DocStore::reload_async`,
`docs/adr/appcore-docs-store.md`), and the frame that installs the text is the only cost left
(`editor_perf::reload_1mb`, `editor_perf::reload_5mb`, Source view, medians of 3 runs of 6 samples each):

|note|UI thread per reload, before|after|time until the new text is in the note|
|-|-|-|-|
|1 MB|0.3-0.4 ms read + 2.6-2.7 ms frame|0.5 ms + 0.2 ms frame|3-4 ms|
|5 MB|1.7-2.0 ms read + 12.0-12.9 ms frame|2.1 ms + 0.4 ms frame|14-16 ms|

The worst stall per change of a 5 MB note went from 12-14 ms to 2.1 ms; the change is on screen about one frame
later than with the blocking read.

The notes the active note links to are prefetched, one per frame while the reader is idle
(`docs/adr/appcore-prefetch.md`). A link followed from the cache opens in the frame of the click
(`editor_perf::link_open_20kb`, `editor_perf::link_open_1mb`, median of 7):

|linked note|frames in the loading state, before -> after|wall time until open, before -> after|
|-|-|-|
|20 KB|2-3 -> 0|9.7 / 10.4 / 12.2 -> 6.7 / 7.8 / 8.2 ms|
|1 MB|2 -> 0|11.4 / 11.7 / 13.8 -> 10.0 / 10.7 / 13.4 ms|

Split view of a big note: the idle layout pass no longer runs in the 150 ms after a keystroke
(`docs/adr/ui-preview-markdown-pipeline.md`). Keystroke at the end of the note, `editor_1mb_split`, `editor_5mb_split`,
`editor_1mb_source`, `editor_5mb_source`:

|note, view|key frame, before -> after|frame after the key, before -> after|
|-|-|-|
|5 MB Split|5.95 -> 2.12 / 2.16 / 2.30 ms|6.07 -> 0.71 / 0.80 / 0.81 ms|
|1 MB Split|0.96 -> 0.87 / 0.91 / 0.92 ms|0.48 -> 0.41 / 0.44 / 0.45 ms|
|1 MB Source (unchanged)|0.76 -> 0.72 / 0.72 / 0.76 ms|0.34 -> 0.31 / 0.33 / 0.37 ms|
|5 MB Source (unchanged)|1.29 -> 1.39 / 1.46 / 1.59 ms|0.29 -> 0.38 / 0.45 / 0.46 ms|

The before values are single runs; the idle pass resumes by itself once the user pauses. Also measured, unchanged:
typing at the end of a 1 MB and a 5 MB Markdown note is 0.5 ms, at the end of a 100 000-line note 0.5 ms (1.5 ms at
its start), and typing at the end of a 1 MB `.typ` note 0.48 ms against 0.47 ms in a tiny one.

### Index generation, tag index and completion triggers

Perf profile unless noted; "before" is the same test with the old behaviour forced.

The indexer bumped its generation for every change batch, so one typing pause did it twice (the re-index of the buffer,
then the save) and every cache keyed on the generation was rebuilt: quick-open's candidates on the UI thread, the
backlink map, the wiki completion snapshot, the virtual-link dictionary. A note whose title, headings, links, tags
and aliases are the same as before now only has its mtime and size refreshed
(`docs/adr/core-index-sectioned-publishing.md`). What that means at 50 000 notes
(`command::tests::typing_pause_at_50k_notes_keeps_the_index_generation_and_the_palette_cache`, 3 runs):

|typing pause, then quick open|before|after|
|-|-|-|
|generation bumps after the re-index / after the save|1 / 1|0 / 0|
|first quick-open keystroke after the pause|27.6 / 24.9 / 24.6 ms|0.6 / 0.3 / 0.4 ms|

The cases are asserted in `iron-sheets-core` (`indexer_keeps_the_generation_when_nothing_linkable_changed`): prose
typing, saving the indexed text, an identical rewrite and a repeated event for a known plain file do not bump; a new
link, an outside change and a new file do, and a later rescan does not read the saved note again.

The tag list is built once per generation and shared (`Index::all_tags`); quick-open's `#` mode used to rebuild it on
every keystroke and the editor's tag completion after every edit pause (one hash-map pass over all notes plus a
`String` per tag; not timed, the test vaults carry no tags). Quick-open tag rows are ranked by match like the other
modes (`tag_rows_are_ranked_by_match_not_by_use_count`): an exact match used in one note, behind 120 weaker matches
that are each used twice, is now the first row where it was not shown at all.

The tag trigger counted every fence line from the start of the note on each update while its popup was open. It now
asks the editor's incremental fence tracker (`wiki_model::tests::tag_trigger_cost_in_big_notes`, one update with the
popup open):

|note|before|after|
|-|-|-|
|1 MB|0.322 ms|0.012 ms|
|5 MB|1.70 / 1.74 / 2.02 ms|0.057 / 0.059 ms|

Links, headings and tags no longer complete inside a code fence, inline code or math
(`links_and_tags_inside_code_get_no_popup`); before, only the tag trigger had that guard.

### App icon

Windows takes the icon from the `.exe` resource (`crates/app/build.rs`). On Linux, `assets/iron-sheets.desktop` and
`assets/icon.{png,svg}` are installed via `scripts/install-linux.sh` (or a distro package) into
`<prefix>/share/applications/` and `<prefix>/share/icons/hicolor/`; the window sets `app_id = "iron-sheets"` so
Wayland task bars and launchers match that entry without the binary writing desktop files at runtime.

### Callouts

Obsidian callouts `> [!type]` in the preview: every type has a colour group shared with the editor's Live view (`theme::callout_color`; note/info/todo blue, abstract/tip cyan, success green, question/warning orange, failure/danger/bug red, example purple, quote grey). `> [!type]-` starts folded and `> [!type]+` open; a click on the title (with its ▸/▾ arrow) folds or opens it. Folding is one pass over the blocks when the document or a fold changes (`layout::folds`), folded blocks take no height and are not laid out. Limits: [issues/ui-preview-callout-fold-limits.md](issues/ui-preview-callout-fold-limits.md).

### Folding headings

An ATX heading (`#` to `######`, not in a code fence or front matter) folds everything up to the next heading of the same or higher level. Source and Live have a 14 px fold column left of the text in Markdown notes (`editor/fold.rs`: the triangle shows while the pointer is on the heading's row and always while folded); the preview draws the same triangle in its left margin; a folded heading ends with a "…" marker (a click opens it). Palette: "Fold all headings" (`edit.fold_all`), "Unfold all headings" (`edit.unfold_all`), "Toggle fold at caret" (`edit.toggle_fold`, the heading whose section holds the caret). The folds belong to the note (`Doc::folds`, `crates/app-core/src/fold.rs`), so the editor and the preview of a note show the same folds; they are kept as heading line offsets and follow edits (an edit that deletes the heading's first byte drops its fold). A fold that hides a caret moves that caret to the end of the heading line; a caret moved into a fold (typing, arrows, find, go to line, outline) opens every fold that hides it.

How it stays cheap: the hidden byte ranges are computed once per (text version, fold change) and cached (`Folds::hidden`); in the editor a hidden unit gets an empty galley (no layout, zero height, `LineCache::apply_hidden`), so the virtualized unit list, the scroll map (`PaneScroll.map`: a hidden line maps to the fold's y) and scroll sync keep working unchanged; the preview gives hidden blocks height 0, skips them in layout and painting, and folds the hidden flag into the block hashes so only the changed run is re-measured. Without folds nothing runs per keystroke beyond an empty-slice compare.

Cost, perf profile, 100 KB note (one heading per section), keystroke / caret-down frame medians. Interleaved before / after, no folds, Source: typing 0.79 0.82 0.51 / 0.87 0.72 0.54 ms, caret down 0.56 0.58 0.30 / 0.57 0.50 0.31 ms (noise). Three runs after: Source typing 0.90 0.90 0.96 ms, Split 1.10 1.07 0.97 ms; with every heading folded (`PERF_FOLD_ALL=1`, the caret's section opens) Source 1.14 1.22 1.04 ms, Split 1.28 1.38 1.01 ms, caret down 0.58-0.85 ms, idle 0.24-0.43 ms: the fold ranges, the editor's hidden flags and the preview's hidden blocks are rebuilt per edit while folds exist (O(note), about 0.1-0.3 ms here). Live was not measured (`perf_typing_100k_live` panics at HEAD on a missing glyph).

Tests: `fold::tests` (app-core), `folding_moves_a_caret_out_of_the_hidden_section_and_toggles_at_the_caret`, `folded_units_take_no_height_or_layout_and_come_back_when_unfolded` (paragraphs), kittest `heading_fold::*` (screenshots `heading_fold_Source`, `heading_fold_Live`, `heading_fold_preview`, `heading_fold_split_sync`). Limits: [issues/ui-heading-fold-limits.md](issues/ui-heading-fold-limits.md).

### Indent guides

Settings > Editor > "Indent guides" (`indent_guides`, off by default): while painting a visible line, the editor reads the leading spaces and tabs of that line's already laid-out galley (so Live mode's substitutions are respected) and draws one 1 px line per full indentation level (tab width) at the glyph x of that level's first column, the height of the line including wrapped rows. No per-keystroke whole-document work: only the lines in view are looked at. Keystroke frame, perf profile, 100 KB note of nested lists and code fences, caret in the middle (`bignote_perf::keystroke_indent_guides_100k`, median of 120, three off/on rounds in one run): before the painting code existed (flag on but inert, loaded machine) off 0.59 / 0.61 / 0.60 vs on 0.58 / 0.60 / 0.60 ms; with the painting off 0.32 / 0.35 / 0.33 vs on 0.34 / 0.37 / 0.33 ms, within noise. `keystroke_100k` (guides off): 0.71 -> 0.40 ms (different machine load; the off path is one bool test per visible line). Screenshots: `indent_guides::indent_guides_paint_in_source_and_live_only_when_on`. Limits: [issues/ui-editor-indent-guides-limits.md](issues/ui-editor-indent-guides-limits.md).

### Readable line length in the editor, whole-line code background

Settings > Editor > Layout:
- "Readable line length in editor" (default off): the Source, Live and Split editors wrap in a centred 900 px column, the width the Markdown preview uses. The gutter moves with the column; caret, clicks, selection, peers and the scroll map all use one offset (`Env::inset` in `editor/view.rs`), presses in the right margin (and the left one when no gutter is shown) still reach the editor. "Toggle preview full width" (`view.full_width`) turns the column off in the editor and the preview together. Needs "Wrap long lines"; embedded editors keep their box width.
- "Code block background in Source view" (default "Behind the text only", as before): "Whole line" fills the row behind each fenced code block in the Source and Split editors, the way Live does (`Live::paint`; Source then keeps the Live block scan, as it already does for embed boxes).

Limits: [issues/ui-editor-readable-width-and-code-lines.md](issues/ui-editor-readable-width-and-code-lines.md). Tests: `readable_width::*` (kittest, screenshots `readable_source`, `readable_live`, `readable_split`, `readable_code_whole_line`), `editor_render_options_default_off_and_roundtrip`.

Cost, perf profile, sidebar hidden so the column is active (`PERF_NO_SIDEBAR=1`, `PERF_EDITOR_RENDER=1` turns both settings on), three interleaved runs, keystroke frame median before / after off / after on: 100 KB fences Source 0.88 0.84 0.87 / 0.88 0.87 0.87 / 0.89 0.91 0.89 ms; 100 KB Source 0.85 0.89 0.95 / 0.85 0.93 0.86 / 0.88 0.87 0.92 ms; 100 KB Split 1.14 1.10 1.01 / 1.15 1.10 1.15 / 1.03 1.08 1.03 ms; caret down and idle frames unchanged (0.50-0.59 and 0.17-0.21 ms Source). Within noise: the per-frame additions are one subtraction for the inset and, with "Whole line", one block lookup and rectangle per visible code row. Live was not measured: `general::perf_typing_100k_live` and `perf_typing_100k_blocks_live` panic on this machine before and after (missing glyph in the test fonts).

### File tree menu, hidden files and indent

- "Open in default app" in the tree menu runs the existing `OpenExternal` command (the `open` crate). "Reveal in file manager" selects the item: Windows `explorer /select,"<path>"`; Linux `org.freedesktop.FileManager1.ShowItems` over the session bus with `zbus` (already linked through AccessKit, now also with its blocking API) on a short-lived thread, falling back to opening the parent folder.
- "Hide files hidden by the OS" (Windows only, default on) drops entries with the hidden or system attribute from the tree; the attribute comes from the directory listing (`DirEntry::metadata` on Windows needs no extra call), so the tree and the index read no more than before. The index skips those entries always, as it skips dot files; on Linux the check is compiled out. The flag is part of the tree cache's config hash, so switching it reloads the tree.
- Collapse all in "Show only this folder" closes the folders under the shown one and keeps a copy of the whole tree's expansion; leaving the view merges it back, and the session saves the merged set.
- Delete on a focused tree row sends the same `Trash` command as the menu (confirmation, trash thread). A clicked row now takes the keyboard focus.
- "Folder indent (px)" (4-40, default 14) is read every frame; nothing is cached by it.

Nothing on the frame path changed beyond one config read per frame, so no timing was taken. Limits: [issues/tree-os-hidden-reveal-delete.md](issues/tree-os-hidden-reveal-delete.md). Tests: `tree::tests::collapse_all_in_focus_closes_only_the_shown_folders_and_leaving_restores`, `tree::tests::os_hidden_means_the_hidden_or_system_attribute`, `command::tests::file_uri_percent_encodes_everything_but_path_characters`, kittest `tree_menu::*` (screenshots `tree_delete_key`, `tree_focus_collapsed`, `tree_indent_32`).

### Hidden folders, folder search and quick open matching

- Settings > Files has two pattern lists with the same glob syntax: "Exclude patterns" (`exclude_globs`, as before: not walked by the tree, the index, the watcher or git discovery) and "Hidden folders" (`tree_hide_globs`, new, default empty). The tree filters with both lists (one `ExcludeSet`, its signature in the tree cache's config hash); the index and the watcher only with the excludes, so a hidden folder's files stay indexed and `[[links]]` / `![[embeds]]` into them resolve. Quick open drops notes and folders below a hidden folder (`ExcludeSet::matches_within`, every leading path component). Changing "Hidden folders" reloads the tree only; the index is not rebuilt. The tree menu has "Hide folder" (hidden list) and "Exclude folder" (exclude list). Old configs load unchanged: patterns an older "Hide folder" wrote into the exclude list stay excludes.
- "Folder notes" (Settings > Files, default on) already switched every folder-note special case off: tree rows (underline, accessibility description, click opens, hidden note row, reveal of the note selects the folder) all go through `TreeModel::folder_note_of`, which returns nothing when it is off; links and the index have no folder-note handling. A kittest covers the off state.
- Quick open lists folders behind "Search folders" (`quick_open_folders`, default on): the folder candidates are the ancestors of every indexed file, built with the note candidates when the index generation or the hidden list changes. Enter on a folder runs `RevealInTree`: Files view, folder expanded, row selected and focused (leaving "Show only this folder" if the folder is outside it).
- Why notes were not found, each with a test that failed before (`palette_model::tests::*`):
  - Names stored decomposed (NFD, as macOS writes them) never matched a composed query: the fuzzy matcher compared code points. `fuzzy::fold` now folds a Latin, Greek or Cyrillic letter with diacritics to its base letter and the query drops combining marks, so `über`, `uber` and `U\u{308}ber` match each other (`decomposed_names_match_composed_queries_and_back`).
  - Words had to appear in query order and `-` had to match a literal `-`: the query was one subsequence with spaces removed. In quick open's file search several words (split at spaces, `-`, `_`) now match independently in any order and their scores add up (`fuzzy_rank_words`; `words_match_in_any_order_and_dashes_match_spaces`). The command palette, tags and wiki-link completion keep the in-order match (`fuzzy_rank`, `fuzzy_match`); they get the accent folding.
  - An exact name deep in the tree was dropped from the 100 results: the score subtracts a quarter of the path length, so 150 `Plan MM-DD.md` at the root outranked `Clients/.../plan.md`. A name bonus now orders the results: name equals the query, name starts with it, name contains every word, then path-only matches (`fuzzy_rank_bonus`; `an_exact_name_deep_in_the_tree_is_not_crowded_out`).
  - Paths longer than 512 characters were matched on their first 512 only, so the file name was never reached. The matcher now keeps the first folder (up to 64 characters, so a root name prefix stays) and the last characters up to 512 in all (`a_long_path_is_found_by_its_name`, `several_roots_and_a_long_path_keep_the_root_name`).
  - With several workspace folders the root folder's name was not part of the matched path, so `work plan` found nothing. Rows now show and match `<root name>/<path>` when the workspace has more than one root (`several_roots_can_be_told_apart_by_root_name`). "Create note" is not offered when the index already resolves the name, also when the note sits in a hidden folder (`no_create_row_for_a_name_that_exists_in_a_hidden_folder`).
  - Notes not indexed yet were already covered (tree-loaded notes, hint "not indexed"); the result cap was not a cause on its own (top-100 by score), only together with the length penalty above.
- Not fixed (symlinked folders and dot folders are not indexed, empty folders are not folder results, non-note files are not offered): [issues/appcore-quick-open-coverage.md](issues/appcore-quick-open-coverage.md).
- Cost, release build, 50 000 notes in 500 folders with non-ASCII names, HEAD and this change as two test binaries run alternately three times on the same (loaded) machine (`cargo test -p iron-sheets-app-core --release palette_rebuild_time_at_50k quick_open_while_scanning -- --ignored --nocapture --test-threads 1`): candidate build 16.7-17.8 -> 24.9-26.2 ms with folder search (500 folder rows), 18.1-18.9 ms without; first query 27.3-28.9 -> 29.8-32.4 ms; keystrokes "no", "not", "note" 5.9-7.7 -> 7.9-10.3 ms; "note 1", "note 12", "note 123" 4.9-5.7 / 2.1-2.5 / 0.4-0.5 -> 7.6-7.9 / 5.5-5.9 / 1.5-1.6 ms (two words are two matches per candidate, and the word "1" alone keeps almost every candidate). Folding is a lookup table for U+0080-U+058F (built once). Ranking still runs on the UI thread: [issues/appcore-palette-ranking-on-ui-thread.md](issues/appcore-palette-ranking-on-ui-thread.md).

### iron-sheets links

`iron-sheets://open?root=<folder name>&path=<path inside it>[&line=<n>][#<heading>]`, modelled on Eclipse's workspace
resource links: the folder is found by name among the workspace folders (of several with that name, the one holding the
file), so a link works for anyone with the same folder layout. Parse, format and resolve live in
`iron_sheets_core::applink` (no GUI): every byte outside `A-Z a-z 0-9 - _ . ~` is percent-encoded, `/` separates the
path on every OS; refused in any segment: empty, `.`, `..`, `:` (drive letters, `C:x` relative joins and NTFS streams on
Windows), a trailing `.` or space, the Windows device names CON, PRN, AUX, NUL, COM0-9, LPT0-9 (any case, with any
extension), plus `\` and NUL anywhere; `resolve` also requires the joined path to start with the root and to be a file.
Unknown query keys are ignored, the scheme is case-insensitive. `crates/app-core/src/applink.rs` hooks into `command::execute` before the core
commands: `Command::OpenUrl` of such a link becomes `OpenPath` (line) or `OpenLink` (heading), `CopyAppLink` copies one
(caret line from the tab's cursor), `RegisterAppLinks` writes the OS registration on its own thread (Windows: three
`reg add` under `HKCU\Software\Classes\iron-sheets` running `"exe" --open-link "%1"`, `CREATE_NO_WINDOW`; Linux:
`iron-sheets-links.desktop` with `Exec="exe" --open-link %u`,
`MimeType=x-scheme-handler/iron-sheets;` and `NoDisplay=true`, then `xdg-mime default`); the result is a status bar
message. `--open-link` as the first argument takes exactly one iron-sheets link and nothing else (no options, no
paths: a launcher that does not encode `"` cannot inject `--screenshot`, `--workspace` or folder arguments;
`iron_sheets_core::applink::link_argument`); a link given among ordinary arguments is opened after the workspace loads. Windows registration is
type-checked only. Limits: [issues/appcore-applink-limits.md](issues/appcore-applink-limits.md).

### Scroll sync in the same frame

Cause of the trailing pane in Split view: egui applies wheel input at the end of `ScrollArea::show`, after the content
was laid out, so the pane under the pointer painted last frame's offset while its `PaneScroll.offset` already held the
new one, and `sync` forced the other pane to the new one: the two panes showed positions one wheel step apart in
every frame of a scroll. `PaneScroll.shown` now holds the offset the pane painted (`scroll_pane_viewport`, the
viewport's top); `sync` drives the other pane from `shown`, and a change of `shown` without a force counts as a user
scroll, so both panes paint matching positions in the same frame (the wheel step still shows one frame after the
event, in both panes). The scroll trace (`render::scroll_sync_smoothness_report`) now records painted offsets;
position error of the follower against the driver while scrolling 6 px per frame (before -> after): editor drives
preview max 6.0 / mean 6.0 -> 0.0 / 0.0 px (warm and cold 800-section note, tall blocks), preview drives editor
max 8.5 / mean 6.0 -> 2.5 / 0.0 px, tall blocks 6.0 / 6.0 -> 0.0 / 0.0 px; at rest 0.0 px in both. Typing at the
bottom of the editor (`render::typing_sync_report`, 60 keystrokes, the editor scrolls 292 px; sync Top and Caret):
0.0 px before and after (the editor's own caret scroll is a force, painted in its frame). Frame cost, perf profile,
1 MB note in Split (`BIGNOTE_SPLIT=1 ... bignote_perf::bignote_1m`, two runs each, before -> after): wheel frame
median 3.27 / 3.05 -> 3.37 / 3.07 ms, idle 2.80 / 2.64 -> 2.94 / 2.61 ms (noise). A big note's preview still
re-renders 150 ms after the last keystroke (debounce, by design; small notes parse in the frame).

### Image sizes, resize handle and display-size decode

`iron_sheets_md::imgsize` parses the size: the last `|` part of a Markdown image's alt text or of a wiki embed's alias
(`300` or `300x200`, digits only), and `width` / `height` of `<img>` (px or a bare number); sizes are capped at
16384 px. `ObjectKind::Image` and
`BlockKind::Image` carry it as `size: Option<ImageSize>` with the alt text stripped of it; the preview lays out block
and inline images at that size (one number keeps the aspect ratio, the column caps it), Live preview reads it from the
alt range. The resize handle (`crate::image_grip`, 14 px, shown while the image is hovered or dragged) paints the image
at the dragged width and on release rewrites only the size part (`imgsize::edit`: replaces `|300`, or appends `|W`;
`WxH` stays `WxH` with the aspect kept): in Live and in the preview one `Transaction` with no selection change (one
undo step, the editor caret stays). The preview also resizes images inside quotes and list items and `<img>` tags
(`md::live::image_resize_at` skips the container markers and rewrites `width` / `height` or adds `width`).
The note image cache decodes to the widest shown width rounded up to 128 px (`ImageCache::hint`, physical pixels;
re-decoded in the background when a wider view asks, the old texture stays until then; one decode per path at a time,
a wider request during it is decoded after it, and a narrower upload never replaces a wider texture; while the
handle is dragged the hint stays at the laid-out width); the fullscreen viewer asks
for the full image (up to 2048 px as before). A 1600 x 800 PNG shown at `|200`: texture 1600 x 800 (5.1 MB) -> 256 x 128
(131 KB). Tests: `imgsize::tests::*`, `live::tests::image_at_finds_the_alt_of_a_whole_line_image`, md
`parse::image_sizes`, kittest `images::image_sizes_apply_in_preview_and_live`,
`images::dragging_the_resize_handle_rewrites_the_size_in_one_undo_step` (Live and Preview, three syntaxes),
`images::a_big_image_shown_small_is_decoded_at_its_shown_size`,
`images::preview_resize_works_in_quotes_lists_and_img_tags_and_keeps_the_caret`,
`images::tests::a_wider_hint_while_decoding_waits_and_a_narrower_upload_never_wins`,
`live::tests::image_resize_rewrites_quoted_listed_and_html_images`, `imgsize::tests::huge_sizes_are_clamped`. Limits: [issues/uiegui-image-size-limits.md](issues/uiegui-image-size-limits.md).

### Change history

Persistent undo, the History sidebar tab (timeline, step diff, undo of an earlier step) and the file-change journal
([guide](guide.md#change-history), decision [adr/appcore-change-history.md](adr/appcore-change-history.md), limits
[issues/appcore-change-history-shortcuts.md](issues/appcore-change-history-shortcuts.md), plan
[plans/change-history.md](plans/change-history.md)).

UI-thread cost: at each save the history is snapshotted as `Arc` clones of the newest groups (no text copied);
converting, encoding, hashing and writing the sidecar happen on the saver thread; loading and the SHA-256 check of the
note's text (`Doc::shared_text`, one copy per version when not already shared), prune and sidecar moves on the undo
worker; clear on its own thread; the step diff on its own thread; selective-undo planning on the change-history worker.

Measurements (2026-12-10, Linux, this machine):
- `undo_store::tests::a_1000_group_history_exports_encodes_and_loads_quickly` (test profile): 1 000 groups, snapshot on
  the UI thread 0.033 ms; convert + postcard encode on the saver thread 3.7 ms; decode + import on the worker 0.44 ms.
- `editor::model_tests::plan_undo_cost_in_bad_cases` (selective-undo planning, on the worker): `perf` profile, a
  replace-all step followed by 1 000 steps of 50 edits each, undo the first: 8.5 ms (1 001 steps); a 500-step chain
  interleaved with 500 steps of 50 edits: 47 ms; an independent step there: 3.9 ms. Test profile: 10.3 / 115 / 5.9 ms.
  The UI thread only clones the `Arc`s of the undo stack and applies the finished plan.
- Keystroke frame, `perf` profile, `bignote_perf::keystroke_undo_history_kept_100k` (100 KB note, 120 keystrokes,
  autosave after 50 ms, the setting off vs on, three rounds): keystroke median 0.52 / 0.39, 0.38 / 0.38, 0.51 / 0.51 ms
  (off / on); following frame 0.30 / 0.24, 0.24 / 0.24, 0.28 / 0.28 ms. `keystroke_100k` with the feature on: 0.52 ms
  keystroke, 0.30 ms following. No measurable difference.

Tests: `editor::model_tests::{selective_undo_of_independent_steps_in_any_order,
overlapping_later_steps_are_a_conflict_and_join_the_closure, selective_undo_matches_a_tombstone_model_for_random_scripts,
doc_selective_undo_is_one_recorded_step, reconstruct_gives_the_text_around_a_step,
export_and_import_round_trip_through_postcard_and_respect_limits}`, `undo_store::tests::*`,
`docs::tests::undo_history_survives_a_new_store_unless_the_file_changed_outside`, `change_history::tests::*`, UI
`it/history.rs` (screenshots `history_timeline`, `history_step_diff`, `history_conflict_dialog`,
`history_after_restart`, `history_files`).

## Larp mode

Optional visual-effects module (`module_larp`, default off) in Settings > Extensions > Larp mode, with individual feature toggles underneath (`larp_galaxy`, default on; `larp_galaxy_solar_systems`, default off; `larp_typewriter`, default off). Professional mode turns Larp mode off while keeping its saved toggles intact unless Settings > Appearance > "No larp mode" (`pro_larp`, default on) is unchecked (`crates/app-core/src/effective.rs`, `crates/app-core/src/modules.rs`).

### Typewriter mode

Distraction-free writing mode (`larp_typewriter`, `View > Larp: Toggle Typewriter mode`, `larp.typewriter`) (`crates/ui-egui/src/larp/typewriter.rs`):
- **Clean centered canvas & auto-focus**: hides menu bar, tab strip, sidebar, status bar, and editor gutter while keeping session tabs/splits untouched, centering prose (including empty notes via preserved top padding) in a 680 px column at 58% viewport height, and automatically focuses the editor cursor so typing starts immediately without clicking.
- **Upward spotlight, ambient sparkles & vignette (`eframe::glow` + CPU mesh fallback)**: illuminates the full 680 px writing column from left margin to right margin and casts a warm upward cone over the recent lines directly above the active writing line, while fading distant upper text and below-line prose smoothly to full background darkness (`darkness = 1.0`) and populating the unlit dark surround with gentle, low-distraction cosmic sparkles (pinpoint stars and slow 4-point glints, masked outside readable text).
- **Practical exit & idle behaviour**: press `Esc` (when no modal/find bar is open) or click the top-edge hover pill to restore full chrome; schedules only a 30 fps sparkle refresh when dark-mode animations are active and zero idle repaints when animations are off.
- **Performance (100 KB Markdown typing, `perf_typewriter_mode_100k_typing`)**: keystroke frame median 0.24 ms (p90 0.31 ms, max 0.54 ms) with Typewriter mode on vs 0.38 ms (p90 0.56 ms, max 0.65 ms) off.

## Rosé theme (neon accent glow)

Built-in theme `rose` (`"Rosé"`, dark base) in `crates/core/src/themes.rs` using a `#000000` background, `#D4AF37` gold main text, `#7300ff` neon royal purple focus ring, dividers, and bloom (`glow = true`, `glow_color = "#7300ff"`), bright lilac-violet character cores (`#b47aff`–`#dcbdff`) for high legibility inside the aura, plus a WCAG-AA warm ivory light variant.
- **High-resolution feathered neon glow (`crates/ui-egui/src/caret.rs`, `crates/ui-egui/src/editor/view.rs`)**: when enabled on a dark theme (and not suppressed by Professional mode's color or effects overrides), draws continuous smooth vertex-interpolated `egui::Mesh` feathered halos (`add_feathered_caret_glow` and `add_feathered_pill`) behind the white-violet caret core and merged accent-character spans (`link`, `marker`, `keyword`, `tag`, `emphasis`, `number`, `math`) on visible paragraphs only (0 overhead when off).
- **Performance (100 KB Markdown typing, `perf_rose_glow_100k_typing`)**: default dark theme keystroke frame median 0.47 ms (p90 0.70 ms, max 0.84 ms) vs Rosé glowing theme median 0.54 ms (p90 0.77 ms, max 1.02 ms).
- Tests: `crates/core/src/themes.rs` (`rose_theme_parses_with_glow_and_gold_purple_palette`), `theme_model::tests::builtin_themes_meet_contrast`, `theme_model::tests::docs_list_exactly_the_theme_keys`, and kittest `themes::rose_theme_dark_mode_has_black_bg_gold_text_and_purple_glow` (screenshot `theme_rose`).

### Galaxy graph

Interactive 3D spiral galaxy of all indexed notes and wiki-links orbiting a central black hole (`crates/app-core/src/larp/galaxy.rs`, `crates/ui-egui/src/larp/galaxy.rs`, `crates/ui-egui/src/larp/gl_renderer.rs`), opened from View > "Larp: Open Galaxy graph" (`larp.galaxy`), the command palette, or the New-tab page:
- **Background layout**: `GalaxyBuilder` lazily spawns a single worker thread when a Galaxy tab opens, reads the workspace index off the UI thread, places notes in 4 logarithmic spiral arms (connected hubs closer to the core, orphans in the outer halo) with 14-iteration cylindrical edge relaxation and differential Keplerian angular speeds.
- **Cluster solar systems (`larp_galaxy_solar_systems`)**: toggleable in the Galaxy HUD or Settings > Extensions > "Galaxy solar systems". Groups linked note clusters around hub Suns with concentric orbiting Planets (some with Saturn-like rings), 2-hop leaves as Moons, multi-note folder clusters, and outer Rogue stars, morphing smoothly on the GPU (`u_solar_mix`) with 0-reupload static orbital ring geometry (`orbit_prog`).
- **GPU rendering (`eframe::glow`)**: lazy OpenGL/GLSL renderer inside `egui::PaintCallback` (no depth buffer required): central black hole with fiery Doppler accretion disk, gravitational lensing halo, scale-invariant photon ring, and deep starfield; 2,000 instanced ambient dust particles; static GPU orbital rings; GPU-animated link filaments; and instanced celestial billboards (stars, solar coronas, lit planets with tilted rings, moons) with analytic black-hole occlusion. Steady-state orbiting uploads 0 bytes to the GPU. Headless/non-GL environments fall back to a projected `egui::Painter` renderer (`paint_cpu_fallback`) with layered horizon glow and zoom-scaled photon ring.
- **Idle behaviour**: zero GPU allocation before a Galaxy tab opens; zero `request_repaint()` calls when paused (once any morph transition settles), when animations are off, or when Larp/Professional mode hides the view.

Measured on 2,000 synthetic interlinked Markdown notes (5,995 edges, 552 solar systems; `cargo test -p iron-sheets --profile perf --test perf -- larp_perf --nocapture --test-threads 1`):
- `build_galaxy`: 3.13 ms (off the UI thread); `build_gpu_upload`: 1.26 ms.
- Galaxy mode 120 animated frames: GPU-prep path (`has_gl = true`) median 0.46 ms, p90 1.86 ms, max 2.63 ms; CPU fallback median 5.15 ms, p90 5.74 ms, max 7.82 ms; `pick_star` median 194.0 µs, max 259.2 µs.
- Solar systems mode 60 animated frames (552 systems, orbital rings): GPU-prep path median 0.73 ms, p90 2.41 ms, max 2.96 ms; CPU fallback median 6.44 ms, p90 7.90 ms, max 9.06 ms.
- Editor typing in a 100 KB Markdown note (`perf_editor_typing_larp_off_vs_on`, two alternating runs): keystroke frame median 0.46 / 0.38 ms with Larp off vs 0.46 / 0.42 ms with Larp on.

Tests: `crates/app-core/src/larp/galaxy.rs` (`larp::galaxy::tests::*`), `crates/ui-egui/src/larp/gl_renderer.rs`, kittest `larp::*` (`crates/app/tests/it/larp.rs`, screenshots `larp_galaxy`, `larp_galaxy_solar_systems`, `larp_galaxy_professional_off`, `larp_typewriter`, `larp_typewriter_empty`), and `perf` `larp_perf::*`.
