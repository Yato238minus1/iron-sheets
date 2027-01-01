# Features in detail

The README lists each cargo feature in one line. This page has the detail: what each feature adds and what a build without it does, the binary size work and the measurements behind performance claims (newest numbers go here, with the command that reproduces them).

Unless an entry says otherwise, the numbers come from one reference computer: Linux, KDE Plasma on Wayland, 6 cores / 12 threads (Ryzen 5 3600), 16 GB RAM, GTX 1660 SUPER. Compare before and after on the same computer, not with these absolute values.

## Cargo features

All on by default except `quotes`, `webview`, `collab`, `plugins`, `office` and the `opinionated` alias; `--no-default-features --features ui-egui,...` picks a subset. `scripts/check-features.sh` type-checks every feature alone and left out.

### `ui-egui`

the egui frontend (default; required, the only frontend)

### `typst`

`.typ` notes, Typst math, symbol panel, embedded Typst math font (`crates/typst-engine/assets/fonts/NewCMMath-Book.otf`, 1.4 MB; text and monospace faces come from the installed system fonts with Settings > Typst > "Use system fonts")

Symbols of a display formula in the preview select one by one: the math worker keeps each glyph's ink box and source range with the cached bitmap; a drag highlights the glyphs it covers (in source order) and copy gives their source (Typst: the typed text from the first to the last selected glyph; LaTeX: the characters shown, e.g. `α`); the whole formula still copies as `$$source$$`. Inline math and Live preview select the formula as a whole. Frame cost with 6 formulas on screen (perf `preview_perf::display_math_frames`, median of 3 runs): idle 0.14 -> 0.14 ms, drag-select 0.14 -> 0.17 ms, with a selection 0.14 -> 0.19 ms.

Draw a symbol tolerates tilted drawings: the recognizer tries the drawing at 0, ±12 and ±24 degrees (small penalty per degree) and aligns each template with its best angle (ADR `symrec-glyph-template-recognizer.md`). Simulated pen strokes from three query fonts (`crates/symrec/examples/eval.rs aliases=1`, release, mean of NotoSansMath, DejaVuMathTeXGyre, DejaVuSans; top-1 / top-5 %): rotated 5° 60.3 / 81.4 -> 63.4 / 85.3, 15° 32.0 / 48.0 -> 60.6 / 84.0, 25° 7.4 / 14.3 -> 56.0 / 79.0; usual distortion (±8°) 61.2 / 83.1 -> 63.3 / 85.5. Orientation pairs (→ ↑, ∪ ⊂, ≤ ≥, ∧ ∨, ⊥ ⊤, ...; the drawn one ranks above its partner): upright 213 -> 227 of 228, at 25° 58 -> 217 of 228. More angles mean more chances for a scribble to pass, so `min_score` went 0.46 -> 0.47: 46 of 60 seeded random scribbles still give no result (as upright-only at 0.46; 41 with rotations at 0.46; test `random_scribbles_are_rejected_as_often_as_without_rotations`). Recognition runs on the recognizer thread, 2.3 -> 3.0 ms per drawing on average (max 13 ms; the five cosine passes use an 8-lane dot product).

File > "Export..." (palette `file.export`, for `.typ` and `.md` notes; a Markdown note goes through the same Markdown-to-Typst conversion as the Typst preview engine) opens a window like Tinymist's export: PDF (standard None / PDF/A-1b..4 / PDF/UA-1, page range), PNG (one image per page, ppi), SVG (per page or merged), HTML (Typst's HTML target, compiled again on demand; normal compiles never build it), Markdown (converted from the HTML element tree; equations as SVG files in `<name>-assets/`) and plain text; Enter exports, Esc cancels, then the system save dialog. All run on the render worker from the last good compile (`Engine::export`). Release, 11 pages, embedded fonts: PDF 3-4.5 ms, PDF/A-2b 3.6 ms, PNG at 144 ppi 150 ms, SVG 10-14 ms, HTML 5.7 ms (0.5 ms cached), Markdown 6.5 ms, text 0.1 ms. No new crates: `typst-svg` and `typst-html` are already compiled into `typst`.

Math renders are cropped to their ink, not to Typst's page: the math worker walks the frame (glyph boxes, shapes with their stroke, images, clipped groups) and grows the page before `typst_render` when anything reaches past it, so `#underline`, `#overline`, `#strike` and `#highlight` boxes (below or above the `bounds` text edges) are never cut, next to fractions and big operators or alone (`crates/typst-engine/src/math.rs` `ink_extent`; tests `tests/it/math_clip.rs`, which failed before: an underline alone at 14 pt and up was cut). One extra frame walk per formula on the math worker, not on the UI thread.

A formula that fails keeps its last render (`MathHold` in `crates/app-core/src/services.rs`, `MathRenderer::math_in_slot`): the slot is the formula's place (preview: note, block index and formula number in the block; Live: n-th display or inline formula of the tab) and held renders are kept per slot and look (size, colour, pixel ratio), at most 64 MiB of bitmaps (oldest dropped first), and used only when the old and new source share at least half of the shorter one as prefix plus suffix (at least 3 bytes, or the whole of a shorter formula) and the held source has not moved to another formula's slot: a copy of the held source elsewhere (same paragraph in the preview's inline formulas, the note for display formulas and in Live) refuses the held render only when that copy's slot does not already hold the same source, and the refused render is dropped. So a formula inserted above another one never borrows that one's render, while editing one of two identical formulas keeps its render, and a one-letter formula keeps its own (`hold_tests`, kittests `math_hold::a_formula_inserted_before_another_does_not_borrow_its_render`, `math_hold::an_edited_copy_of_a_repeated_formula_keeps_its_render`). Live keys its looks by formula text, so identical formulas share one look; it re-resolves a formula in its slot whenever its (start, text) pair is new (`held_at`), which also covers formulas shifted by an edit above them; while a formula re-renders after a keystroke its last render stays, or in the preview the last error when it never rendered (no placeholder box in between: the box had another height, so what stands below jumped at each key). In the preview a Mermaid or D2 block that never rendered does the same: its source with the last error stays while the next try runs (`Slot::err` in `images.rs`), so what stands below moves only for a new source line and for the first picture (`typing_jump`). The preview draws a red one-line error under a display formula, in the gap to the next block, so it takes no height (full message on hover; the same for the error of a Mermaid or D2 diagram that keeps its last picture; where the gap is too small, as in a tight list, a red `!` badge stands there instead; `typing_jump`) and a red `!` badge on an inline one; Live draws the badge on the rendered formula. Switching "Math syntax" drops all held renders.

Formula size limit and preview memory: a formula with more than 8 KiB of source (`MATH_SOURCE_LIMIT` in `crates/app-core/src/services.rs`) is not sent to Typst; preview and Live show "Formula too long to render (N KB, limit 8 KB)" with the source (the preview shows its first 8 lines, at most 8 KiB, then `…` and the message; kittest `md_preview::a_formula_over_the_size_limit_shows_its_source_and_a_message`, unit test `a_formula_over_the_size_limit_is_refused_without_a_render`). Typst's render time grows with the square of a one-row display formula (perf profile, `x_i + sin alpha + frac(a, i)` per line: 200 lines / 6.4 KB 45 ms, 400 lines 128 ms, 800 lines 454 ms, 5,000 lines / 173 KB 16.4 s and about 80 MB kept per render), and the result is only 1 to 3 px high once it is scaled into 4,096 px. The preview's block layout cache was bounded by count only (600 layouts, dropped after 30 frames unused only once over that count), so every re-parse of a huge block while typing kept another layout of it: a `$$` without its closing `$$` turns the rest of the note into one paragraph, about 38 MB of galley per re-parse at 5,000 lines and about 0.8 GB at 100,000 lines, which is why Split view passed 8 GB within a minute. The cache now also has a budget of 256 KiB of laid-out text (`LCACHE_TEXT_BYTES`, `BlockLayout::text_bytes`): over it, layouts not used in the last 30 frames go, then all but the ones used this frame. `editor_perf::math_typing_after_an_unclosed_display_block_in_split_view` (20,000 lines below an unclosed `$$`, Split, 40 keys, perf profile; asserts less than 100 MB growth after the 10th key): before 695 MB after 10 keys, 1,822 MB peak; after 530 / 531 MB after 10 keys, 536 / 538 MB peak (two runs). 5,000 lines: 189 -> 463 MB over 40 keys before, 191 -> 242 MB after. 100,000 lines (by hand, same test): before killed by the 8 GB cap, after 2,037 MB after 10 keys and 2,043 MB peak; each re-parse there still laid out the whole paragraph on the UI thread (key frame p90 1.4 s).

Huge paragraphs in chunks: the Markdown parser (`emit_para`, `chunks` and `cut` in `crates/md/src/parse.rs`, so the section cache stores the chunks too) cuts a paragraph of more than 16 KiB of text (`SPLIT_BYTES`) into blocks: at the 64th line break (`CHUNK_LINES`) when that is within 4 KiB (`CHUNK_BYTES`), else at the last line break within 4 KiB, else (one line longer than that) after the first space past 4 KiB that is outside a code span or link (a word cut; no such space in the next 4 KiB: at the next character whose source column is known). Each line break carries its source line from comrak's source positions (`build_lines` in `crates/md/src/inline.rs`), so a code span, formula, inline HTML or link that spans lines no longer keeps the paragraph whole and every chunk starts on its own source line; the chunks of one long line all hold that line (overlapping line ranges, which `fix_lines` allows only for a `Spacing::None` chunk; `Block::continues_line_of` tells such a chunk). Each chunk is its own block with its own hash, source lines, galley and height estimate, so the preview's block virtualization lays out only the visible chunks and a keystroke re-lays out only the chunk it changed (a word cut sits at the first space past 4 KiB from its chunk's start, so an edit before it usually moves it with the text and the later chunks keep their hash; when an insert pushes another space across that limit, or a delete pulls the cut's space back before it, the cut moves and the later word-cut chunks of that line get new hashes and are laid out again when visible). A chunk after the first has `Spacing::None` (no gap) and its containers are not `first` (no second bullet or task box); spans, links and inline objects are cut at the border, so styles that cross it carry on in the next chunk. Copy joins chunks with one line break, or with nothing after a word cut; find sees the text as it was (blocks joined with `\n`, word-cut chunks with nothing); the scroll-sync map gets one point per chunk at line breaks and spreads one long line over all its chunks; a word-cut chunk records the byte column where it starts in its source line (`Block::col`, with the chunk's first line, from comrak's source positions of the inline node at the cut, recorded by `build_lines` only; a text node whose source bytes equal its text maps directly; one with entities or backslash escapes is walked by `step` side by side with its text, with a cursor that only moves forward, so the cuts of one paragraph cost linear time, and the walk stops at the first spot where an entity's text is ambiguous instead of guessing; inside a one-line code span the column skips the backticks and padding; a cut is placed only where that column is known, so a code span or URL of 100 KB is cut too, but the rest of a text node the walk cannot follow is not), so the preview caret and search hit take the chunk of a long line and its source range from these columns (`chunk_src` in `crates/ui-egui/src/preview/markdown.rs`) without aligning over the line; a `^block-id` embed takes every chunk of its paragraph (an id at the end of a middle chunk is not the paragraph's end). The Typst conversion (`to_typst`, Typst preview of a `.md` note and export) parses without chunking (`parse_full(.., split: false)`), so a long paragraph stays one Typst paragraph with its hard line breaks and code spans intact. Shorter paragraphs keep one galley. A chunk border breaks the row (a word-cut row ends short), and with soft line breaks shown as spaces a border at a line break shows as one. `preview_perf::huge_paragraph_frames` (perf profile, Split, cursor near the start, 30 keys, two runs each, another agent building at the same time): one 300 KB line before 3 blocks, first layout 90.7 / 90.7 ms, re-layout after a key (`md.layout` max per key, median) 60.2 / 61.2 ms, worst frame after a key med 61.1 / 62.1 ms; after 77 blocks, first layout 2.8 / 2.8 ms, re-layout 0.70 / 0.72 ms, worst frame after a key 1.15 / 1.21 ms; the key frame itself (editor work on the 300 KB line) med 5.1 / 5.1 ms before, 6.1 / 5.9 ms after (not attributed; the preview caret is off and the parse runs on the worker). 300 KB paragraph with a code span across every second line: before 3 blocks, first layout 110.1 / 112.3 ms, re-layout 111.6 / 111.8 ms, worst frame after a key 112.5 / 112.8 ms; after 85 blocks, first layout 4.0 / 3.0 ms, re-layout 1.31 / 1.29 ms, worst frame after a key 1.85 / 1.69 ms, key frame 0.39 / 0.45 ms (before 1.04 / 1.66 ms). Earlier, line-break chunks only: `editor_perf::math_typing_after_an_unclosed_display_block_in_split_view`, now at 100,000 lines below an unclosed `$$` (Split, 40 keys, perf profile): before key frame med 21.2 / p90 1,284.6 / max 1,336.2 ms, next frame p90 102.5 ms, 2,040 MB after 10 keys, 2,057 MB peak; after key frame med 7.4 / p90 8.5 / max 9.5 ms, next frame p90 0.9 ms, 240 MB after 10 keys, 279 MB peak. At 20,000 lines before: key frame p90 223.5 ms. Tests: `parse::a_long_paragraph_is_split_at_line_breaks` (LF and CRLF, multibyte text, bold and a link across borders), `parse::a_short_paragraph_and_a_long_one_in_a_list_item`, `parse::chunks_of_a_long_paragraph_start_on_their_source_line` (code spans, inline HTML and formulas across lines), `parse::a_huge_single_line_is_cut_after_spaces_outside_code`, `parse::a_huge_line_inside_a_paragraph_keeps_the_lines_around_it`, `parse::chunks_cut_at_a_break_cover_every_source_line`, `parse::chunks_cut_inside_a_line_record_their_source_column`, `parse::chunks_of_a_huge_line_after_a_code_span_across_lines_take_its_line`, `parse::a_huge_code_span_and_a_huge_url_are_cut_too`, `parse::entities_and_escapes_at_a_cut_give_the_exact_column_or_no_cut`, `parse::a_padded_code_span_is_cut_at_exact_columns`, `sections::a_long_paragraph_is_split_the_same_way_by_the_section_cache`, `sections::a_huge_line_is_split_the_same_way_by_the_section_cache`, `typst_out::a_long_paragraph_stays_one_typst_paragraph`, `typst_out::a_huge_line_stays_one_typst_paragraph`, `typst_out::a_huge_paragraph_keeps_every_hard_break`, `typst_out::a_huge_inline_code_span_stays_one_raw`, `embed::tests::a_block_id_embeds_every_chunk_of_a_long_paragraph`, `embed::tests::a_block_id_inside_a_long_paragraph_is_not_its_end`, kittests `md_preview::a_huge_paragraph_is_laid_out_in_chunks_that_select_find_and_sync_across_borders`, `md_preview::a_huge_single_line_is_cut_into_chunks_that_copy_find_sync_and_show_the_caret` and `md_preview::the_caret_finds_its_chunk_on_a_huge_line_with_wiki_links_to_headings`.

Math highlighting in the editor: each `$...$` / `$$` section of a Markdown paragraph is split by a token pass, Typst math through `typst_syntax::parse_math` and the `.typ` tag map, LaTeX through a byte tokenizer (`crates/typst-engine/src/math_hl.rs`, `math_tokens`), colours from the theme roles (functions = link, symbols = tag, `^ _ & \\` = keyword, numbers, strings, comments, delimiters = marker). With "Math syntax" Auto a `$$` block is detected once for the whole block, from opener to closer (or the end of the note when it is never closed): small notes walk the lines whose highlighter tokens are all math (`math_block` / `block_latex` in `crates/ui-egui/src/editor/highlight.rs`), big notes take the block from the window highlighter's math region (`WindowHighlighter::math_block`, a binary search); the decision is memoised per block while a frame lays out its lines and is taken from the block's first 8 KiB (`math_looks_like_latex` in `crates/app-core/src/services.rs`, also used by the math completion popup; the preview does not render a formula above that size), so all lines of a block share one syntax and a line without a backslash in a LaTeX block is LaTeX too. An edit within those first 8 KiB restyles the whole block (`grow_over`; the layout cache restyles the visible lines and lets the others be laid out again when shown), an edit further down cannot change the decision and restyles only its lines; the minimap's row hash includes the block's decision (`an_edit_in_a_display_block_restyles_the_whole_block`, `a_long_display_block_has_one_syntax_and_a_flip_restyles_all_of_it`). The window highlighter no longer rescans an open region from its opener: an edit inside a fenced, math or comment region starts at the line before the edit in the region's state and rejoins the old region at the first unchanged line in the same state (`Sync::rejoin` in `crates/md/src/highlight/window.rs`; 20,000-line open `$$`: an edit re-highlights at most 4 lines, `an_edit_inside_an_open_math_block_rehighlights_only_its_lines`; the random-edit window tests still match the full pass). Typing after an unclosed `$$` with the minimap on (`editor_perf::math_typing_after_an_unclosed_display_block`, perf profile, Source, key frame medians, two runs each, load average 3.6 before and 4.3 after): 100,000 lines below, Auto 17.3 / 16.4 ms -> 4.58 / 4.63 ms, Typst 13.1 / 11.9 ms -> 4.47 / 4.46 ms; 2,000 lines below Auto 1.22 -> 1.11 / 1.11 ms, Typst 1.13 -> 0.87 / 0.84 ms. Of the gain, about 7 ms is the region rescan and about 5 ms (Auto only) the math completion popup's syntax check, which read the whole open formula on every key and now reads its first 8 KiB (`the_syntax_of_a_long_formula_comes_from_its_first_part`); Auto and Typst now cost the same; the remaining 4.5 ms were not profiled further. Typing in the first 8 KiB of a closed `$$` block, which restyles the whole block on every key (`editor_perf::math_typing_in_the_head_of_a_long_closed_display_block`, perf profile, minimap on, key frame medians, one run): 3,000-line block (small-note path) Auto 2.22 ms, Typst 1.85 ms; 20,000-line block (big-note path) Auto 2.71 ms, Typst 2.90 ms. Two preview panes over the layout-cache budget keep each other's layouts: over the budget the cache keeps every layout used in this or the previous egui pass (`pass_frames`; one pane's show used to drop the other pane's layouts; kittest `md_preview::two_preview_panes_over_the_layout_budget_keep_each_others_layouts`, which laid out 20 blocks in 5 idle frames before). Earlier history: 956 ms before the block span was bounded, 15.1 ms with the region lookup. a ```` ```math ```` fence is tokenized as math also with "Code block highlighting" off or without the `codehl` feature (`fence_memo`); without the `typst` feature there is no math tokenizer and math keeps one colour (the tokenizers live in the Typst crate by design). Test: `a_display_block_has_one_syntax_and_a_math_fence_needs_no_code_highlighter`. Tokens are cached per formula text (thread-local map, cleared at 4 096 formulas), so typing outside a formula tokenizes nothing and typing in one tokenizes only it (unit test `math_tokens_are_cached_per_formula`). Cost per formula (test profile): LaTeX 1.3 us for 68 bytes, Typst 9.9 us for 61 bytes. Keystroke frame typing inside a formula of a note with 300 formulas (`perf` test `math_note_typing_in_a_formula`, perf profile, three alternating runs each, machine load 10-12, key frame median): Source 0.66-0.69 ms without highlighting, 0.69-0.80 ms with it; Live 0.68-0.74 ms, 0.62-0.90 ms (within noise).

Math autocomplete (Settings > Editor > "Math autocomplete", default on): static tables built once on a background thread when a Markdown editor first has the keyboard (`crates/typst-engine/src/complete.rs`: 1 273 Typst names = codex symbols + 46 math functions with snippets; 879 LaTeX names = the converter's table + tex2typst-rs + 59 snippets; 2.5 ms; glyphs kept only when the embedded math font has them, checked there, not per frame), ranked on the UI thread (prefix matches by length, then `fuzzy_rank`, 50 items: 46-153 us per keystroke), model and tab-stop session in `crates/app-core/src/editor/math_complete.rs` (the stops are mapped through the document's edits, `Doc::changes_since` + `map_pos`, so an edit elsewhere, by another caret, a paste or an undo, moves them and the session ends only when the caret leaves the snippet or the edit history has a gap; test `edits_elsewhere_map_the_stops`), popup in `crates/ui-egui/src/editor/math_popup.rs` (virtualized rows). Same perf test with the popup opening on every second key: key frame median 0.74-0.91 ms (Source) and 0.83-1.23 ms (Live) against 0.69-0.80 / 0.62-0.90 ms with the setting off; max 1.5-2 ms (6.6 ms once) after moving the glyph check off the frame (before: 6-11 ms when the popup first opened, from `has_glyph` lookups).

Typst completion, hover and go-to-definition in `.typ` notes (`crates/typst-engine/src/ide.rs`, UI `crates/ui-egui/src/typst_ui/ide.rs`): `Engine::ide` queues one request per document on its own `typst-ide` thread (a newer one replaces the queued one; replies carry version and caret and are dropped when either moved); the worker keeps a per-document `Source` (incremental `replace`) and file cache and passes the last good compile to typst-ide for labels. Typing two letters of a name, `#` or `.` asks after 30 ms of quiet (only with "Completion on type" on; Ctrl+Space always); the reply's list is then filtered on the UI thread while the word grows (prefix, then `fuzzy_rank`, no new request) and stays open until whitespace is typed, so path strings and `@fig:a` labels keep it. Tab walks the placeholders of an accepted snippet, and go-to-definition puts the caret on the defined name's column, also in another file. Path completion lists up to 2000 files, the note's own folder first and then the workspace root level by level, walked on the IDE thread only when the caret is in a path string; typst-ide picks the extensions per function and parameter and writes the paths relative to the note's folder. Two additions in `ide.rs`: a string typed with "Auto-close brackets" off has no closing quote yet, and typst-ide offers nothing there, so an empty answer inside an open string on the line (escaped `\"` skipped, nothing after a `//` comment) is asked again with `"` (and the parentheses of the line left open outside strings) appended at the caret, and the accepted path gets its closing quote; a string that starts with `/` gets the same files as paths from the workspace root (`"/img/a.png"`, `VirtualPath::join` of the note's folder and the relative path). Tests: `ide_completes_paths_by_function_relative_and_rooted` (engine), `typing_a_path_in_image_offers_files_of_that_kind_and_enter_accepts` (kittest). Every folder on the way to such a file is an entry of its own above the files (`folders`): accepting it (Enter, Tab or a click) writes `"img/` and keeps the list open with what is inside, and a typed folder restricts the list to it, without a new request (kittest `accepting_a_folder_keeps_the_list_open_inside_it_and_a_typed_folder_restricts_it`). A click on a row of this list used to close it without accepting anything (the press took the keyboard focus from the editor). Hover asks after 0.4 s on the same word; tooltips fall back to the standard-library docs when the document does not evaluate up to that point. Worker time (debug engine test, `ide_completes_describes_and_finds_definitions`): completion 1.4-3.7 ms, tooltip 0.1 ms, definition < 0.1 ms. Keystroke frames, perf profile (`editor_perf`, median / p90 ms, before -> after): 300 KB `.typ` typing `a` 0.50 / 0.62 -> 0.52 / 0.70, 1 MB 0.53 / 0.81 -> 0.56 / 0.82 (noise), typing `#imag ` with the popup open 0.44 / 0.55 -> 0.58 / 0.74 (the popup's layout and filter). Hover tooltips and `x.` completions run `typst::trace` (a full compile, about 200-400 ms in a 400-section note in the debug engine test); they used to run on the two render threads ahead of page renders, so three traces held both threads and a page waited for them: 343 ms and 408 ms in two runs for hover (`ide_traces_never_hold_up_page_renders`, debug), the length of one trace. On the IDE thread the same page is ready in 0.6-1.7 ms while the traces run (hover 1.7 ms, `x.` 0.6 ms; one trace 210 ms).

Click in the Typst preview or PDF pane -> source: the worker answers every click (`SourceTarget`: this file, another file, a package, nothing), so the UI reports at once instead of after the 3 s timeout; a click that hits no glyph takes the nearest glyph within 24 pt (horizontal distance counted a quarter), text from an `#include`d file opens that file. All tabs on one main file share the compiled document, its pages and the place in it, so that jump compiles nothing and keeps the page where it was; two visible panes keep their own places. The caret moves without taking the keyboard focus and the target line flashes for 1.2 s. Scroll sync of `.typ` notes: the compile worker maps every source line of every file of the project to its place on the pages (`crates/typst-engine/src/anchors.rs`), the UI moves those lines along with edits until the next good compile (`PageLines` in `crates/app-core/src/scrollsync.rs`), and both preview kinds turn them into their own scroll map. Cost on the compile worker, 110 pages, release, 4 interleaved pairs, load 8-12: the map takes 8-12 ms, 1.3-1.7 % of a first compile (0.56-0.76 s) and 5.3-6.2 % of the compile after a one-character edit. The whole compile after such an edit went from 2.6-3.3 s to **0.13-0.19 s**: the click map before searched the syntax tree from its start for every piece of text (`typst-bench`, "long document"; `the_line_map_of_a_long_document_is_a_small_part_of_the_compile`). Keystroke frame in Split with 100 pages (`editor_typst_100_pages_split_typing`, letters and Enter, perf profile, 10 interleaved pairs, load 5-22): median 0.44-0.88 ms before, 0.46-0.89 ms after, no measurable difference. Small steps (6 px) in one pane move the other at most 6.6 times (editor leads, over a page break) and 1.4 times (preview leads) as far.

Without it: math stays source text

### `pdf`

Typst PDF export (needs `typst`; drops the krilla PDF stack)

Without it: no Export PDF command; the keymap entry says it is not built in

### `typst-packages`

`@preview/...` Typst packages downloaded over HTTPS (needs `typst`; drops ureq, native-tls and the libssl runtime dependency)

Without it: only packages already on disk (`@local`, the Typst cache) resolve; a missing `@preview` package is a diagnostic in the preview

### `mermaid`

` ```mermaid ` blocks as diagrams in the preview and in Live preview (Settings toggles; merman; resvg is shared with `excalidraw`). Diagrams are shown `font size / 15` times their SVG size (fitted to the column).

The render width is the column width rounded up to 1024 pt (`mermaid::render_width`; the preview column is at most 900 pt), so opening or closing the sidebar or resizing the window never renders a diagram (or a block Excalidraw embed) again, the image is only scaled (rendered textures get mipmaps, `TextureOptions::with_mipmap_mode`, which egui_glow generates on upload, so a 1024 pt render shown in a narrow column stays sharp instead of aliasing) (before: 64 pt buckets, a sidebar toggle started a new render; `mermaid::toggling_the_sidebar_keeps_the_diagram_without_a_new_render`, `a_column_width_change_keeps_the_render`). A font zoom still renders at the new scale and shows the previous image scaled meanwhile; when a cached layout's image is already released, the diagram paints the slot's current image (only when its aspect ratio matches within 2 %) instead of an empty background box (`paint_diagram`, `paint_excalidraw`; `mermaid::zooming_keeps_the_diagram_under_the_text_above_in_every_frame` checks every zoom frame for a diagram block, no `diagram-blank` paint and no diagram-background pixels outside the diagram).

Rendered diagrams are cached on disk (`<cache>/mermaid`, one file per diagram, theme, width and scale: labels + PNG, ~100 KB for a small diagram; a tall 4 Mpx render measured 1.0 MB, about 0.25-0.32 bytes per pixel, so an entry at the 8 Mpx cap is ~2.5 MB; the newest kept up to 400 files and 200 MB), so a note opened again, also after a restart, skips the font load and the layout. Measured on an 8-node flowchart (perf profile): render about 25 ms, 28-32 ms the first time (2026-12-22, merman); a cache hit is 3.7 ms (read + PNG decode), the background write 4 ms.

Arrows: the renderer's edge paths (`mermaid_svg::Edge`) are kept with the labels (`DiagramText::edges`, also in the disk cache, `mermaid_cache::VERSION`, `iron-sheets-mermaid-8` since the notes) and matched to the source line that declares each edge by its node ids (`[*]` for the start and end of a state diagram; a sequence message must be the whole line up to its colon) (`diagram::edge_lines`: `from`, an arrow token, then `to` on one line, `%%` comments skipped, the n-th equal edge to the n-th such line). In the preview a pointer within 6 px of an arrow (not over a node or label) highlights it with a hand cursor, a click sends `ScrollToLine` for its line, and the preview caret (`caret::Mark::Path`) is drawn along the arrow when the editor caret is on that line outside a label's text. Tests: `diagram::tests::*`, `mermaid_render::tests::edges_carry_their_ends_and_a_path_inside_the_diagram`, the cache round trip, kittest `mermaid_ux::edges_are_hoverable_clickable_and_carry_the_preview_caret` (screenshots `mermaid-edge-hover`, `mermaid-edge-caret`).

Renderer: merman 0.13.1 (`crates/ui-egui/src/preview/md/mermaid_svg.rs`). Front matter (`title`, `config.theme`, `themeVariables`, `flowchart.*`) and `%%{init: ...}%%` are the renderer's own; a syntax error starts with its line (`line 3: ...`). What merman leaves out without an error (icons, images, repeated commit ids, bare class names, ...) is named in red below the picture, in Live preview as a badge with that text on hover (`mermaid_svg::not_drawn`; `mermaid_render::tests::what_is_not_drawn_is_named`, kittest `mermaid_ux::what_a_diagram_leaves_out_is_named_below_it`).

Round 2 fixes (R3): Inline renders are capped at 8 Mpx (16 384 px per side) instead of 2048 px per side, so a tall TD diagram is rendered at its shown size x pixels per point and drawn in tiles (`paint_diagram` and Live use `ImageCache::tiles`); before, a 30-node TD chain at 2 px/pt was squeezed to 2048 px high. Edge labels carry the edge they belong to (nearest label anchor, `Label::edge`, in the disk cache), so the preview caret on `C -->|yes| D` lands on that edge's `yes`, not the first `yes`; a caret on one line of a multi-line label (class members) finds that line. Tests: `mermaid_render::tests::{tall_diagrams_stay_sharp_at_their_shown_size, front_matter_title_and_theme_are_honoured, dotted_edges_rank_their_target_below_the_source, forward_edges_never_run_backwards}`, `caret::tests::{same_text_edge_labels_are_told_apart_by_their_edge_line, one_line_of_a_multi_line_label_is_found}`, kittest `mermaid_r3::*` (screenshots `r3-mermaid-*`).

Scrolling (2026-12-18): a diagram laid out while its render was still running no longer keeps the 80 pt placeholder height as final; the idle layout pass lays it out again once the render is in, so the scroll height and Split sync are right before the diagram is reached (`mermaid::heights_are_final_once_every_diagram_has_rendered`; before: 4919 pt content height for the test note with every render done, 7116 pt after scrolling through). Near the end of a note a block growing above the view (a render landing) used to move everything on screen: the anchor offset was clamped to the previous frame's content height, and egui's rubber band then pulled the forced offset back as overscroll; the forced offset is now clamped to the new height and the rubber band is off on frames with a forced offset (`scrollsync_egui::scroll_pane_viewport`; `mermaid::diagrams_finishing_above_the_end_of_a_note_move_nothing_on_screen`, before: the visible blocks jumped 380 pt, then 5 pt). A diagram whose texture was unloaded over the 192 MB texture cap is requested again when it comes within the prefetch range (one screen above, two below) instead of on its first painted frame, so it does not show the blank code-coloured box while scrolling in (`mermaid::diagrams_unloaded_off_screen_are_back_before_they_scroll_in`), and a second image-cache poll in one frame (Live editor in Split) no longer lets the next frame evict a texture painted in the last one (`images::tests::a_texture_painted_last_frame_survives_a_second_poll_in_that_frame`). Every frame of a step-by-step scroll down and up (60 and 240 pt per frame, Preview and Split) paints each visible block, each diagram at its final size with all labels, no blank box, no block moving against another and no new render (`mermaid::scrolling_away_and_back_keeps_every_diagram_painted_at_its_size`, `scrolling_up_from_the_end_paints_every_block_in_every_frame`, `scrolling_the_editor_in_split_keeps_every_preview_diagram_painted`).

Without it: a mermaid block is a plain code block (also in Live preview), no Settings rows for it

### `d2`

Off by default (in the full / `--all-features` set). ` ```d2 ` fences as diagrams in the preview, in Live preview and in the viewers; the fence names the renderer, ` ```diagram ` stays a code block. The d2-rs library crates (`=0.1.14`, MPL-2.0, D2 0.10.1, TALA included) run in process; they need Rust >= 1.98.1 (the workspace's `rust-version` stays 1.95 for every other build) and turn on serde_json's `preserve_order` and `float_roundtrip` for the whole build.

Pipeline: `mermaid::Job` (shared with Mermaid: 10 s timeout, stuck-thread limit, catch_unwind, 64 kB / 2000 lines, tiles, the designed states) -> `d2_render::compile` (parse, compile, layout with ELK, `dagre` or `tala`, scenes of every board) -> `d2_play::Player` (D2's own scene graph and rasteriser) -> one still picture, the label text of every board and, when something moves, a film. Everything of the D2 0.10.1 tour is drawn: all shapes, `sql_table`, `class`, sequence diagrams, grids, `near`, Markdown, LaTeX and code text, icons and image shapes, patterns, gradients, sketch mode, legend, all themes with `theme-overrides`, `pad`, `center`, `scale`. `d2_picture::tests::everything_in_the_tour_is_drawn_like_the_librarys_own_png` compares 14 still diagrams with the library's own PNG (fewer than 0.1 % of the pixels may differ by more than 2 of 255). Characters that D2's fonts do not have (Chinese, Arabic, ...) come from the system's. Dark app theme: theme 200 unless the diagram sets `theme-id` / `dark-theme-id`. D2 pictures are not kept in the disk cache (a compile takes milliseconds).

Files: `@imports` and local pictures resolve like Markdown images and only inside the workspace's folders (links on disk are followed by hand and checked before and after the file is opened); a changed, new or deleted file redraws its diagrams. Pictures from the web use the preview's own consent and cache: a line "name (load from host)" stands under the diagram in the preview and in Live and above the bar in the viewers; the D2 crates never open a connection. A picture never turns a diagram into an error: an SVG with parts that D2 refuses (Inkscape's own format, `<marker>`, ...) is redrawn, one that is broken or missing leaves its placeholder. Of 88 SVG drawings from `/usr/share/doc` 82 are drawn as vectors, 6 as pictures, none is left out (before: 10, 60, 18).

Interaction: labels are selectable text. When the layout engine cannot do what the source asks (`near` a shape, `top` / `left`, a size on a container, a line from a container into itself; `d2_features.rs`, the checks of D2's command line), the diagram is drawn as well as it can be and a line under it names the shape and the engines that can. Tooltips and links work on shapes and connections (web address, note path, `[[note]]`, `layers.x`, `_`); Tab reaches them, Enter follows. A click on a shape (beside its text, which is for selecting) or on a connection goes to its source line; the caret on that line marks the shape in the preview. A diagram that is copied with formatting takes its loaded web pictures along.

Motion (Settings > Animations; since 2026-12-26 only after the play button unless `d2_autoplay` is on, times divided by `d2_speed`, 0.1 to 5; a diagram without boards has the play / pause button alone; a board link in a paused diagram zooms and then rests; export ignores both settings): `style.animated` on connections, shapes and legend entries, moving icons (`icon.style.animated: true`, `1200ms`, `2/s`, any icon shape or picture), pictures that move by themselves (GIF, APNG, WebP, with their own delays and loop count, and SVG with SMIL or CSS animations, drawn at up to 30 pictures a second on the worker; also in GIF and video exports; at rest an SVG looks as without its animation; reading and drawing 12 pulsing dots, 57 pictures, takes 13 ms at 128 px, 110 ms at 512 px and 400 ms at 1024 px, 0.1 to 1.8 MB, once per file and size, perf profile, best of 7, computer busy), and playback of `layers`, `scenarios` and `steps`. With `animate-interval` a diagram plays by itself under autoplay: a board stays for the interval, longer when its change takes longer or its caption and notes need more time to be read (17 characters a second, as in D2); `animate-duration` gives the changes between boards and the zoom into a layer their time. Without an interval the play button gives every board one second; under autoplay a line that moves by itself runs first: one click pauses it, and as nothing plays then, the next one starts the tour. Between two boards everything glides that D2 can animate: places, sizes, routes, colours, strokes, fonts, opacity, variables, grids, table rows, messages, notes drawn stroke by stroke, captions; shapes, lines and whole sequence diagrams take the straight way where D2's own poses jump, and a label that changes the end or the side of its connection glides there, also beside a moving icon. A click on a board link takes D2's camera (without `animate-duration` a zoom of 0.35 s), then the steps of that layer play in a loop; play returns to the tour. The bar has previous, play / pause and next, and a slim line, one piece for every board as in D2, to drag or step with the arrow keys; with an `animate-interval` it has D2's progress colours (`animate-progress-color`), without one or with `animate-progress: false` those of the app. Speeds are D2's: an icon travels 180 units a second or takes the time given, at most 64 are under way on a connection, a change between boards takes at most 600 s (`moving_icons_have_the_speed_and_the_launches_of_d2`, `changes_between_boards_follow_the_curve_of_d2`, `times_are_milliseconds_and_the_line_needs_an_interval`). A change has 60 poses a second up to 4.8 s, then 288 in all, fewer in very large tours. One clock drives everything in a diagram, in the note and in its viewers. A tour that is too large or too slow loses its transitions first and its other boards last, with a line under it that says why; a film whose frames take longer than 250 ms three times in a row pauses and says so.

Animated SVG pictures (`d2_film.rs` and its neighbours; the app's own reading, usvg draws each picture): `<animate>`, `<animateTransform>`, `<animateMotion>` (paths of several pieces too), `<set>`, with `begin` (also `a.end+0.2s`), `end`, `max`, `restart`, `accumulate`, `calcMode="paced"`; CSS animations on opacity, colours, stroke, `transform` and the single `translate` / `rotate` / `scale`, flips (`rotateX`, `rotateY`), place and size, `d: path()`, `filter`, and along an `offset-path`; `linear()` curves, `animation-play-state: paused` (that part holds its pose), `var()`, simple `calc()`, `@media` as on a wide light screen without reduced motion, `@supports`, and rules with `:nth-child` and its relatives, `:not()`, `:is()`, `:where()`, `~`, `[a^=b]`, `[a$=b]`, `[a*=b]`. A line with a `pathLength` is drawn as in a browser. A SMIL element that is not valid is left out and the others play; where leaving an animation out could hide or misplace something, the picture stands still.

Cost of motion: only the places that move are painted again (`d2_spots.rs`), with the same pixels as a whole frame. One worker thread paints, one frame is in flight per picture and one texture is updated in place, with at most 2 million pixels while it moves and 8 million at rest. While a board of a playing tour rests, only its piece of the progress line fills up, with at most four repaints a second and no new picture. Cost of that in a 1280x800 window (perf profile, virtual compositor, process CPU time over 4 x 20 s in turn, a busy machine): 2.05 % of a core without it, 2.3 % with it, 2.9 % at ten a second. Scrolled away, minimised, paused or with Animations off nothing repaints and the worker sleeps (kittest `d2::*` checks this); 30 s after a film was last shown its memory is given back. A film holds at most 256 MB (fonts and pictures once for all its boards) and counts in the picture cache.

`.d2` files: a tree kind with outline (`d2::outline`), Source, Split and Preview; `![[x.d2]]` and `![](x.d2)` on their own line draw them in a note, in the preview and in Live view (there in the box of an embed, `editor/embed.rs`, with the bar for boards; with "Render D2 diagrams" off the box shows the source). The file is drawn as one fence (`preview/md/d2_file.rs`).

Editing help (`crates/app-core/src/d2/`, in `.d2` files and in ` ```d2 ` fences): problems with their place after a 300 ms rest (`check`, on a worker), completion from `d2-rs-editor`, "Format D2". Typing in the middle of 2000 lines (`d2_typing_perf`, perf profile, 1100x720, 2026-12-25): key frame median 0.51 ms, p90 0.59 ms, frames after it 0.22 ms, against 0.28 / 0.37 / 0.21 ms in the same text as `.txt`; with the completion list open 2.15 / 2.33 / 2.22 ms. In a ` ```d2 ` fence of that size 2.73 / 2.97 / 2.28 ms, in a ` ```rust ` one 2.07 / 2.33 / 2.29 ms.

Newer syntax: the library reads D2 0.10.1; what 0.11 and 0.12 added is translated or drawn by us. Works: the default look of 0.11; `layout: auto | hierarchical | orthogonal | sequence | grid | cycle` with all their options, also from classes, globs, variables, imports and steps; grid maps, shares and `fit`; numbered (`paired`, `filled`, `tinted`, `inline`), mirrored and branched sequences, lost and found messages, `create` / `delete`, message `height` and earlier starts; ports; connections on connections; lists of endpoints, `null`, `suspend` and `[*]`; pills for end labels, decimal strokes, coloured patterns, theme names, `title` / `description`; the precedence and globs of 0.12. New lines, badges, pills and ports take part in the changes between boards, and cells glide when a step gives them another place in a `map` or switches the layout. What is not supported ends in a message or an editor mark that names it. Drawing time (dev profile, 2026-12-25): routing 0.2-5 ms in small diagrams, 7-25 ms for 30 services, 0.16-0.30 s for 100. A film (perf profile, 2026-12-25): ten steps of a numbered sequence 0.11 s, 0.08 s of it to put the badges on every frame; eight steps of 30 services with ports 0.20 s.

Export ("Export D2 diagram", or the export command on a `.d2` file; `preview/md/d2_export.rs`): SVG, PNG, GIF, PDF, PPTX, text, and MP4 / WebM when `ffmpeg` is on PATH (raw frames through stdin, a temp file next to the target that is renamed at the end, 15 minutes at most). GIF and video show what the preview shows: a GIF 50 pictures a second during a change and 30 with the progress line, a video 60; a diagram that moves without boards becomes one turn of its slowest movement (a video repeats it to 4 s or more). Tooltips and links are listed under the picture in PNG, GIF, PDF and PPTX. One worker thread; several boards of an SVG, PNG or text export become `name-2-layers.x.svg` and so on, with the links between them kept.

Your own `d2` program (`d2::own`, `preview/md/d2_own.rs`; config fields `d2_program`, `d2_program_path`, never from a workspace's settings): called without a shell with `--allow-local-files=false`, text on stdin, PNG or GIF on stdout, 8 s and 64 MB at most, killed with its children. Its call was tried with the real D2 0.12.0 (2026-12-26): still, dark, moving, several boards, and the errors for a wrong shape, a local picture and an import; 80-200 ms for each.

Times (perf profile, 2026-12-25, 2 px/pt, ELK, one labelled animated edge per node, best of 5, `d2_picture::tests::d2_times`): source to first picture 4.4 ms for 3 nodes, 38 ms for 50, 212 ms for 300 (the SVG way before: 13 / 70 / 224 ms); one frame of the animation 1.7 / 20 / 99 ms at the size it has while it plays (228 / 2048 / 1855 px wide, at most 2 million pixels), on the worker thread. Since 2026-12-26 only what moves is painted again (`d2_spots::d2_frame_times`, perf profile, load below 2, median of 7, two runs, old and new way in turn): 300 connections of which one moves 88-93 -> 5.0-5.2 ms a frame, ten 88-93 -> 6.8-6.9 ms, all 103-109 -> 51-54 ms (only the smaller label masks help there), a grid of 300 shapes with one moving line 32 -> 5.8 ms, 50 connections that all move 19-20 -> 18-19 ms; the first frame of a board is a whole one (42-53 ms with 300). Before the look and the syntax of 0.11 and 0.12 it was 4.0 / 33 / 188 ms and 1.7 / 17 / 88 ms (both builds in turn): at 50 nodes 3 ms are the round corners, with square ones a frame takes 17.5 ms, and 2.4 ms the steps for the newer syntax. First picture with Chinese labels 88-94 ms (302 ms with the whole system font instead of the characters in use). A frame with a 4000x3000 photo in it 0.7-0.9 ms (95-100 ms when the library decodes it). Tours of 10 steps with `animate-duration: 500`: 50 nodes 2.6 s and 59 MB, 100 nodes 3.2 s and 74 MB until the first picture; with an emoji in a label 15.9 MB (1577 MB when every picture had its own fonts). App frame (UI thread, `d2_perf`, 1100x720): 12 animated edges shown median 0.20 ms, p90 0.25 ms, scrolled away 0.15 / 0.17 ms; a tour of 11 boards with transitions playing 0.20 / 0.24 ms, paused 0.20 / 0.23 ms; two moving icons 0.19 / 0.22 ms, with Animations off 0.18 / 0.20 ms; in Live view the 12 animated edges as a fence 0.20 / 0.24 ms, as an embedded `.d2` file 0.21 / 0.25 ms. The upload of a frame to the graphics card is not in these numbers.

Lines that we route ourselves (ports, `d2_newer_tests::d2_port_times`, perf profile, 2026-12-26, machine busy, one run): 30 shapes with 50 lines 43 ms to the picture, 100 with 170 142 ms (76 ms without ports), 300 with 500 621 ms (159 ms without ports), on the worker thread. Editor tools (`d2::hostile_tests::d2_tool_times`, 1 MB stack, best of 5): for 4 / 64 / 1024 KB outline 0.7 / 13 / 218 ms, Format D2 1.3 / 24 / 384 ms (both stop at 64 KB), completion 1.3 / 25 / 376 ms and the check 15 / 419 / 4461 ms on their worker.

Compared with the original: 1,925 small diagrams, most of them about the newer syntax, went through D2 0.12.0 and through our version, and a script compared boxes, lines and messages (2026-12-26). Both draw 1,614 of them: 1,261 differ by 2 px at most, 66 by up to 12 px, 287 by more (ELK against ELK where no engine is named; D2 itself would take dagre there); both refuse most of the others, and in 44 cases the messages differ. Of 12 everyday diagrams (containers, grids, tables, sequences, styles), each with ELK and with dagre, the boxes of 11 are within 2 px in both; the twelfth, with Markdown, code and a formula, differs in the shape of its bullets and a code background. Eleven of the 24 drawings are kept as a test for boxes, texts and the ends of lines (`everyday_diagrams_stand_where_the_original_puts_them`).

Binary size (Linux x86-64, stripped, release profile but thin LTO for both builds, 2026-12-25): 89 037 000 bytes without `d2`, 123 664 080 with it (84.9 -> 117.9 MiB, **+33.0 MiB**). That was before `.d2` files, the export and the newer syntax, which add 5.0 MB (perf profile: 134 832 952 -> 139 879 896 bytes), nearly all of it code: the files embedded for it have 0.1 MB. The d2-rs crates are built at opt-level "s" (root `Cargo.toml`, `[profile.release.package.d2-rs-*]`), only the two that draw every frame, `d2-rs-raster` and `d2-rs-scene`, at 3. With the fat LTO of the release profile the build without `d2` has 82 669 064 bytes; the one with `d2` is not measured, linking it needs more than 8 GB of memory. Before the scene renderer replaced the SVG way, `d2` added 21.3 MiB (fat LTO, 2026-12-18).

Defaults for diagrams that name none (`d2::own::Defaults`: `d2_layout`, `d2_theme`, `d2_dark_theme`, `d2_sketch`; `vars.d2-config` wins): used by the preview, Live, the viewers, copying as rich text and the export, not by your own `d2` program.

Without it: ` ```d2 ` fences are code blocks (highlighted), no Settings rows; the config fields stay.

### `codehl`

syntax colours in fenced code blocks (syntect, two-face; Settings toggle; free when `typst` is on, which links the same syntax dump)

Without it: code blocks are plain text, no Settings row

D2 (` ```d2 `, in the preview and in the editor's fences, the same worker) has a byte tokenizer too (`d2_runs`, one pass over the whole block so block strings and block comments span lines): every reserved keyword of the d2 parser (`SIMPLE_RESERVED_KEYWORDS`, `STYLE_KEYWORDS`, `COMPOSITE_RESERVED_KEYWORDS`, boards; `d2_keywords_match_the_parser` checks the list against d2-rs-core under `--features d2`) plus the `d2-config` keys, case-insensitive and only in key position (keyword); connectors `--` `->` `<-` `<->` `-->` (type); labels after `:` (string), values of keywords such as `shape: cylinder` (type), numbers, `true`/`false`/`null` (number); `"..."` strings with `\` escapes (function colour for the escape), `'...'` strings, block strings `|md ...|`, `|||ts ...|||`, ``|`md ...`|`` (tag as keyword, body as string); `#` and `"""` comments; `${var}`, `...${var}`, `@import`, `...@import`, globs `*` `**` and the parent `_` (function); filters `&` `!&` (keyword); numbers inside `[...]` of a key (edge index) (`d2_is_tokenized`, `d2_connectors_and_key_positions`, `d2_labels_after_colon`, `d2_strings_and_escapes`, `d2_block_strings_and_block_comments`, `d2_globs_parents_vars_imports_and_filters`, `d2_keywords_are_case_insensitive_and_brackets_hold_values`), in every build with `codehl`. 2000 lines: 3.7 ms on the worker (test profile, `codehl::tests::d2_measure`), cached by content hash like every language. Mermaid (` ```mermaid `, ` ```mmd `, `.mmd`/`.mermaid` files) has no syntect grammar: a byte tokenizer on the same worker (`mermaid_runs` in `crates/ui-egui/src/preview/md/codehl.rs`) colours diagram keywords and directions (keyword), arrows (`-->`, `-.->`, `==>`, `->>`: type), strings, numbers and `%%` comments; words inside node labels (`[...]`, `(...)`, `{...}`) stay plain (`mermaid_labels_stay_plain`); cached and incremental like every other language (`mermaid_is_tokenized`, `codehl::svg_and_mermaid_are_coloured_in_files_and_fences`). ` ```svg ` / ` ```xml ` and `.svg` files use syntect's XML grammar (`svg_and_xml_use_the_xml_grammar`).

Code files (any extension the tree shows that is not a note, image or PDF; else the `#!` line or the file name) are coloured in the source view with the same highlighter: the file is cut into blocks at top-level items after a blank line, never inside a block comment or multi-line string (finding the cuts of a 288 KB file takes 0.77 ms per edit, before 0.37 ms, `rustc -O`; an opener that never closes costs one forced cut) (at most 300 lines / 32 KB each), each block is one cached job keyed by its text, so an edit re-highlights only its block on the `codehl` worker while the old colours stay. 250 KB `.rs` file, typing in the middle, perf profile, three runs, codehl off (= before: plain) -> on: key frame median 0.57 / 0.38 / 0.70 -> 0.86 / 1.11 / 0.95 ms (rerun after the review fixes: 0.31 / 0.72 / 0.82 -> 0.86 / 1.05 / 1.25 ms), next frame 0.28 / 0.29 / 0.36 -> 0.28 / 0.38 / 0.37 ms, first 3 frames after open 0.45 / 0.57 / 0.75 -> 0.50 / 0.47 / 0.47 ms. `cargo test -p iron-sheets --profile perf --test perf -- editor_perf::code_file_250kb_typing --nocapture --test-threads 1`.

### `font-lilex`

the embedded Lilex font (4 faces, ~440 KB each), the default of the editor and the preview since 2026-12-20: the empty `editor_font` / `preview_font` config value means Lilex, so configs that never picked a font switch too: a config with the old default (empty value, Hack in the editor, Ubuntu in the preview) now shows Lilex in both, and so does professional mode, which uses the defaults (its preview was Ubuntu). Pick Hack / Ubuntu in Settings to keep the old look. The font lists are Lilex (`"lilex"`), Hack (`"hack"`; preview `"mono"`) and Ubuntu (`"sans"`); the empty value shows as the first entry the build offers. New-tab buttons and recent commands stored for the old empty entries (`setting:Editor font=`, `setting:Preview font=`) are migrated on load to Hack and Ubuntu, what they set before. The faces were already parsed at startup by default (ligatures in the preview, on by default, use them), so the font set loaded at start is unchanged; only the text is laid out with Lilex instead of Hack / Ubuntu (Lilex is a monospace font, so preview lines are wider). Typing, before (`editor_font = "hack"`, `preview_font = "sans"`) -> after (defaults), `editor_perf::editor_1mb_source` / `editor_1mb_split`, perf profile, two runs each: Source key frame median 0.79 / 0.66 -> 0.58 / 0.75 ms, paste 1.63 / 1.58 -> 1.39 / 1.85 ms, wheel 0.33 / 0.38 -> 0.33 / 0.40 ms; Split key frame 0.92 / 0.84 -> 0.73 / 0.90 ms, wheel 3.53 / 3.54 -> 3.47 / 3.62 ms (no difference beyond run-to-run noise).

Without it: the empty value means Hack in the editor and Ubuntu in the preview (as before), and the lists do not offer Lilex; an explicit `"lilex"` value shows "Lilex is not built into this binary"

### `kanban`

Kanban boards (Settings toggle)

Without it: `kanban-plugin` notes are plain Markdown

### `git`

branch/dirty count in the status bar, tree badges, diff gutter, a Git panel (stage, unstage, discard, commit, push, pull, fetch, branches, remotes, init, stash, amend, file history; Settings toggle); a branch switch refused for local changes offers "Stash and switch"; repos inside other repos' untracked folders are listed too; unstaging a rename unstages both paths. No implicit writes: every git call carries `--no-optional-locks`, `GIT_OPTIONAL_LOCKS=0`, `-c gc.auto=0` and `-c maintenance.auto=false`; background calls are read-only (asserted per call with a logging git wrapper, and `.git/index` is byte-identical after scans of a stat-dirty tree); fetch, pull and push only on command; `git --version` once per git program on the worker, below 2.30 the panel shows a one-line hint

Per-workspace repository folders and author (Settings > Extensions > Git, stored as `git` in the workspace file, absent = defaults): include and exclude folder lists prune the nested-repo walk itself (an excluded folder is never read; with an include list only the folders on the way to it are), and a workspace folder's own repository is dropped before `git status` runs. Measured with the unit test `the_walk_never_enters_excluded_or_unrelated_folders`: excluding a folder with 50 subfolders cuts the walk from 55 to 3 directory reads; an include list reads 2. The walk sees `.git` in the listing of each folder instead of asking for it first: 5,010 folders with 9 repositories take 0.42 s instead of 0.56 s on Windows 11 (`nested_repo_search_over_five_thousand_folders_is_fast`, dev build, best of 5, four interleaved rounds, other builds running). Hiding a repository in the panel is a display filter only. The author (global `git_name` / `git_email`, per-workspace override) goes to the commit and stash calls as `-c user.name=` / `-c user.email=` arguments; nothing writes a git config file

Without it: no Git code and no `git` processes

### `calendar`

Calendar sidebar tab, daily notes (Settings toggle) and "Insert template"

Daily note names use the Moment.js date tokens Obsidian uses: `YYYY YY Y`, `Q Qo`, `M MM Mo MMM MMMM`, `D DD Do`, `DDD DDDo DDDD` (day of year), `d do dd ddd dddd` and `e`/`E` (weekday), `W WW Wo` + `GGGG GG` (ISO week and its year), `w ww wo` + `gggg gg` + `e` (locale week); `[text]` is literal, every other letter stays as typed. A name that does not fix one day (year with month and day, or with day of year, or a week year with week and weekday) falls back to `YYYY-MM-DD`. Like Obsidian (Moment's locale follows the app language), names, ordinals and the locale week follow the app language, with Moment's own locale data: English `Sa`/`Sat`/`Saturday`, `7th`, weeks start Sunday and week 1 holds 1 January; German `Sa`/`Sa.`/`Samstag`, `7.`, `März`/`Okt.`, weeks start Monday and week 1 holds 4 January (ISO). Switching the app language therefore renames future daily notes whose format uses names or ordinals. No time tokens (a daily note has no time). The calendar view itself (month heading, weekday row, and the first day of the week when that follows the language; a day's screen-reader label stays in the app language) uses Settings > Extensions > "Calendar language" (default: the app language; English or German; `calendar::lang`); daily note names stay with the app language.

Without it: no calendar code

### `quotes`

a random quote at the bottom of the empty-tab page (laid out below the page's rows and recent notes, so a small window scrolls instead of overlapping) as the quote with `— author` on a line below it (in a quotes file the last ` - `, ` — ` or ` -- ` on a line separates the author); the quotes file is read on a worker thread (never on the UI thread) and read again when it changes: a worker compares its modified time and size at most every 2 s while a new-tab page or the Settings quote list is drawn, and at once after a file-watcher event (`newtab::Live`; a file that turns unreadable or empty is reported once and the last good quotes stay; kittest `newtab::an_edited_quotes_file_shows_on_the_next_new_tab_without_a_restart`); each tab picks its quote from its own seed (`Tab::seed`, derived from the tab id and a per-run salt), so a tab keeps its quote and new tabs pick again; Settings rows "New-tab quotes" and "Quotes file" (off by default: enable with `--features quotes`)

Settings > Appearance > "New-tab quote" picks one fixed quote (default "Random"); the list is read from the same worker-loaded quotes file.

Without it: no quote code, no Settings rows (the background images stay)

New-tab background images (every build, 2026-12-16). An entry of "New-tab background images" may be a folder: every image directly in it (formats this build decodes, plus `.svg` with `svg`; not recursive; names starting with `.` are skipped, AppleDouble `._x` included; paths stay `PathBuf`, so non-UTF-8 names load; symlinks are followed), listed and sorted on a worker and listed again when the folder's modified time changes (same `Live` check as the quotes file; kittest `newtab::a_folder_of_background_images_is_listed_and_refreshed`). The Settings row has "Browse folder…" next to "Browse…" (`PathKind::FileOrFolder`), its check says "no images in this folder" for an empty one, and "New-tab background image" lists the expanded images (the combo lays out only its visible rows). Loading: the image is decoded for the page size (`ImageCache::hint` with the cover width), large rasters are box-averaged by a whole factor before the final resize (`images::shrink`), an SVG without `<text>` is drawn without loading the system font database, JPEG/PNG/WebP/TIFF EXIF orientation is applied in the shared decoder and the probed size is the turned size (`images::open`, `header`; unit test `exif_orientation_turns_the_image_and_its_size`), a tab remembers the image it picked (`NewTabUi::picked`) so a folder that grows does not reshuffle open tabs (kittest `newtab::an_open_tab_keeps_its_image_when_the_folder_grows`), a folder that fails to list does not hold back the others and is reported once (`Live::last_err`, unit test), an SVG counts as having text also for prefixed elements (`<svg:text>`), the new-tab cache keeps at most 4 textures while a page is shown and 1 (the prefetched) otherwise (`ImageCache::keep_recent`), the decoded textures stay in the image cache when the list changes (before, every list edit or professional-mode toggle dropped them), and the image the next new tab will pick (`Tabs::next_seed`) is decoded ahead while idle, also with a note in front (`newtab::prefetch` drives the cache's queue itself; kittest `newtab::the_next_image_is_decoded_while_a_note_is_in_front_and_closed_pages_free_textures`). Cause of the report "one background image takes longer to load": that image was large (full-size decode plus a Triangle resize to 2048 px cost more than the decode) or an SVG (the first SVG of a run loaded every system font, ~0.75 s). `perf_newtab_background_image` / `perf_newtab_image_folder_and_prefetch` (perf profile, 1100x720 window, first frame of a new tab until the image is painted), before -> after: small PNG 800x600 8.9 -> 10.3 ms; JPEG 6000x4000 321.9 -> 227.1 ms; PNG 6000x4000 381.6 -> 273.3 ms; JPEG 3000x4000 252.3 -> 147.4 ms; WebP 4000x3000 411.9 -> 285.1 ms; SVG 6000x4000 758.8 -> 6.5 ms; same image on the next tab 0.2 ms both; after a list edit cold again (the cache was dropped) -> 1.5 ms (one worker round trip to list again); next new tab over a folder of six 4000x3000 photos (each about 250 ms cold before, no prefetch) median 1.3 ms, max 1.7 ms. The remaining cold time is the full-size JPEG/PNG/WebP decode itself (image 0.25 has no scaled decode).

### `spell`

spell check in the Markdown source editor (Settings toggle, off by default): red underline under unknown words outside code, math, links, tags, front matter and HTML; right-click for suggestions or "Add to dictionary"; dictionaries in UTF-8, ISO8859-1 or ISO8859-15 (the `.aff` `SET` line; another encoding switches only that language off, with a notice); a hyphenated word is right as a whole, joined without hyphens (when every later part is capitalised), or when each part is, alone or with its hyphen (`Adress-` from German compound first parts; only wrong parts are underlined; `teh-2` still checks `teh`); suggestions are filtered through the same check, so a chosen one is never flagged. While a paragraph is edited, words already known to be wrong keep their squiggle until the recheck arrives (only new words wait); measured with `bench_decorate_an_edited_paragraph` (test profile, 60-word paragraph, cache miss): 7.0-9.6 µs with no known bad words, 7.6-10.9 µs with 1000 (3 runs); `typing_in_a_paragraph_keeps_its_squiggles`: the squiggle vanished on 6 of 6 keystrokes before, 0 after; `bench_spell_keystroke_frames` keystroke frame median 1.83-2.34 ms before, 2.10-2.49 ms after (3 runs each, shared machine, within noise). Ctrl+. ("Fix spelling at the caret") opens the suggestions keyboard-first; the per-frame check is one bool test while no fix is pending: `bench_spell_keystroke_frames` keystroke frame median 1.39-1.42 ms (spell on) / 1.39-1.43 ms (off) before, 1.29-1.41 / 1.24-1.35 ms after (3 runs each, same build directory, the ui-egui changes of WP7 stashed for "before"; within noise). The paragraph cache (8192 paragraphs) drops the least recently used half when full; measured with `bench_paragraph_cache` (dev profile, 3 runs each, LRU vs the earlier FIFO): hit 5.0-5.3 vs 5.2-5.4 ns, hash + miss of a 60-byte paragraph 12-16 vs 14-16 ns, insert 31-37 vs 27-31 ns (the eviction pass, amortised). An abbreviation is right when the dictionary or the personal list has it with its dot (`bzw.`, `usw.`). The word menu and the interim squiggles key a flagged word by its text plus the character on each side (a hash, no allocation), so a right `bzw.` next to a wrong `bzw` elsewhere gets no suggestions and no interim squiggle, and a part flagged in one hyphenated compound marks nothing outside it; `bench_decorate_an_edited_paragraph` (release, 3 runs each, 1000 known bad words) 7.1-8.0 µs before, 6.9-7.3 µs after. The worker also caches each word's verdict (65536 words, cleared when full, on a dictionary or personal word change and on a language change), so an edited paragraph rechecks only new words; `bench_recheck_after_one_edit` (release, 50 000-word synthetic dictionary, 2000-word paragraph, median of 20): recheck after a one-char edit 0.82-0.86 ms without the word cache (`MAX_VERDICT_LEN` set to 0), 0.29-0.46 ms with it (4 runs each, shared machine)

Without it: no spell code, no `spellbook`

Dictionaries are searched in `<config>/hunspell` first, then in "Dictionary folders" (docs/spell.md). Personal word list entries may carry endings (`zeilenbasiert/e,es,en,er,em` accepts each form; docs/spell.md). Settings, "Personal word list" shows `spell-words.txt` with its path, Open file / Reveal in file manager, × per word and an add field; adding and removing run on the spell worker (removal rewrites the file through a `.part` file and a rename) and clear the word-verdict cache. The list is a virtualized scroll area (8 rows high). German gender forms (2026-12-19): `Kolleg:innen`, `Kolleg*innen`, `Kolleg_innen`, `Kolleg·innen` and `Kolleg:Innen` are one word, checked as `Kolleginnen` (`Kolleg/innen` is skipped like every word with a slash); when the dictionary lacks the joined word, such a form is right when its stem or stem + `e` is (`Lehrer:innen`, `Teamkolleg*innen`); without a separator only the dictionary decides (frami has `Lehrerinnen` and `Teamkolleginnen`). A flagged joined word offers "Add to dictionary" but no suggestions. "Check partly formatted words whole" (Settings, on by default): `**Cre**ate`, `~~cr~~eate`, `==cre==ate` are checked as `Create` and underlined whole (`cargo test -p iron-sheets-app-core --features spell --lib -- --ignored bench_decorate`, cache miss on a 60-word paragraph with 1000 known bad words, before -> after: 42.0 -> 42.9 us, noise)

### `spell-download`

Settings, Spell check, "Download dictionaries": a selector of 20 common languages (LibreOffice Hunspell dictionaries at tag `libreoffice-24.8.4.2`, raw GitHub URLs in `crates/app-core/src/spell/download.rs`); the download runs on its own thread (Downloading with a spinner, Failed with the reason and Retry), checks that the `.dic` starts with a word count and that the engine can decode the pair, writes `<id>.aff` then `<id>.dic` into `<config>/hunspell` through `.part` files and reloads the spell worker, so the language shows up switched on. Downloaded languages have Remove. HTTPS through ureq 2 with native-tls, the client typst-kit already uses for `@preview` packages (no new crate in Cargo.lock)

Without it: no download row and no `ureq` from this crate; dictionaries from the folders still work

### `remote-images`

Images with an http(s) address in notes load after a click and the question, or by themselves in trusted folders and workspaces; download, limits and disk cache in `crates/app-core/src/remote_images.rs`. HTTPS through ureq 2 with native-tls (already in the tree). Tests: `remote_images::tests` (app-core, local server), kittest `remote_images::*`

Typing and scrolling with the whole change of 2026-12-22 (remote images, `![](x)` embeds, paths with spaces), 1 MB note in Split, before / after interleaved, two runs each: key frame median 1.08, 0.60 / 0.54, 1.18 ms; preview edit frame 1.58, 1.61 / 1.12, 1.24 ms; preview wheel 0.50, 0.47 / 0.44, 0.44 ms: no difference beyond the noise.

Without it: a remote image is a link

### `updater`

Checks `https://api.github.com/repos/<REPO>/releases/latest` (`REPO` in `crates/app-core/src/lib.rs`: `Yato238minus1/iron-sheets`, which also builds the README link of "About iron sheets") and compares its tag with the build's version (semver; a pre-release is older than its release). Settings, General, "Automatic updates": Off, Check and notify (default), Download and install automatically. The startup check runs at most once a day (`update_checked` in the config), on frame 3 and on its own thread, only in the real binary (not in `--bench-startup`, `--screenshot` or the UI tests); "Check for updates" in the command palette checks now. A notice above the right end of the status bar shows each state: Checking (palette only), Update available x.y.z with Download & install, Release notes, Later; Downloading N%; installed with Restart now and Later; failed with the reason and Retry. Every notice (this one and the left-hand toasts) has an x button that closes it at once (here the same as Later). Up to date is a status bar message; a failed background check is a status bar error, not a notice.

Install: downloads `SHA256SUMS` and the bare executable asset of this platform and build variant (`iron-sheets-x86_64-unknown-linux-gnu`, `iron-sheets-x86_64-pc-windows-msvc.exe`, with `-full` or `-opinionated` after `iron-sheets` for those builds; other platforms get "Open release page"), refuses it unless its SHA-256 matches, writes `<exe>.new` next to the running executable with its permissions, renames the running file to `<exe>.old` (`.old1` to `.old3` when an older process still runs from that name), renames the new one into place (rolls back if that fails) and removes `.old` (on Windows a running exe cannot be deleted, so the next check removes it). Restart now quits through the normal Quit (unsaved notes are saved or asked about) and starts the new executable after the window has closed (a cancelled quit drops the restart). When the executable lives under `/usr`, `/nix`, `/snap`, `/app` or `/var/lib/flatpak` (a package manager's), when its folder is not writable or the release lacks the asset or the sums, the button is "Open release page" instead. HTTPS through ureq 2 with native-tls (already in the tree for `typst-packages`); SHA-256 from `sha2` 0.11 (pure Rust, MIT/Apache-2.0). Releases: [release.md](release.md)

Without it: no update check, no Settings row, no `sha2`; the `update_mode` config field is ignored

### `wayland`, `x11`

Linux windowing backends (Windows ignores them); a Linux build needs at least one

Without it: no window on Linux without one

### `accesskit`

the screen-reader tree (AccessKit, drops the zbus stack on Linux)

Status bar messages and toasts are live regions (errors assertive, the rest polite; progress text is not). Every text link in view in the Markdown preview is a focusable `Link` node, one per link also when it wraps: Tab order is reading order (the header links of a stuck table come after its rows), Enter or a screen reader click follows it, the mouse path is unchanged. Task boxes are `CheckBox` nodes named with the item text. Cost of the links on an idle preview frame with 130 links in view (perf profile, Windows, with and without in turn in one run, median of 1000 frames, three runs with other builds running): 0.20 / 0.21 / 0.40 -> 0.23 / 0.24 / 0.45 ms, with a screen reader 0.23 / 0.24 / 0.23 -> 0.30 / 0.44 / 0.30 ms.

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
simulated strokes (font skeletons with distortion), not real handwriting.

### `svg`

`.svg` files are `FileKind::Svg` (iron-sheets-core): they load as text and open in split view, the XML source coloured by
the code-file path (syntect XML, needs `codehl`) and the preview drawn by resvg 0.47 (already in the tree through
typst-render, mermaid and excalidraw; no new crate). The preview is the Excalidraw viewer
(`crates/ui-egui/src/preview/excalidraw.rs`) fed the source as SVG: 300 ms debounce after the last edit, render on a
worker thread with a 10 s timeout and at most two stuck threads, the last good render stays with a truncated error line
(full text on hover), Retry and View source; Fit (also scales small drawings up), 100%, zoom buttons, Ctrl+wheel and
drag to pan. The drawing is rendered at the pane's pixel width (power-of-two buckets; a resize or zoom renders the next
bucket, a failed zoom render is not retried for the same bucket), and an edit whose text hashes to the last render's
(FxHash; undo back to it) renders nothing. Untrusted input: no external resources (`<image href>` to files or URLs is
never resolved; `data:` PNG/JPEG/WebP/GIF only, and only when the header says at most 16 Mpx, so a tiny file that
claims 16384² is refused before it is decoded), files and open sources over 16 MB are not parsed, output is capped at 2048 px base / the
zoom texture budget, malformed or hostile documents (unclosed tags, entity expansion, `<use>` fan-out, zero/huge/NaN
sizes) fail with a message (`preview::excalidraw::tests`). `![](x.svg)` / `![[x.svg]]` in Markdown probe the size and
render through the same guarded path at the image's display width; the size probe reads only the root `width`,
`height` and `viewBox` with roxmltree (re-exported by usvg) and falls back to a full parse for relative units: 1.6 ms
instead of 119 ms for a 200 KB document (`probe_time_of_a_200kb_svg`, `--profile perf`), so one big SVG no longer
holds up the other image placeholders on the shared probe thread.

Measured 2026-12-11, `--profile perf`, 12-core machine shared with other builds
(`perf svg_200kb_typing_and_render`, 200 KB SVG with ~1 250 transformed groups of Bezier paths, gradient fill, text and
a blur filter on every 50th): open 2.1 ms (2 frames); first preview ready 2.2 s after open, which includes loading the
system font database once; typing in the source with the preview visible: key frame median 3.7 ms (p90 4.7, max
5.9), next frame 3.3 ms (p90 4.3); re-render after typing 627 ms from the keystroke, of which 300 ms is the debounce
(about 330 ms render of this document). For reference the same run's 250 KB `.rs` file with codehl: key frame 1.3 ms.

Zoom of that SVG until the sharp picture is there, with the 250 ms pause (2026-12-26, perf profile, quiet machine, five
runs in turn, medians): 476 -> 414 ms, because the parsed picture is kept. Its memory counts towards the cache limit with
8 x the source plus 300 bytes for each letter and 20 letters for each label; measured 1.5-10 x the source for shapes, about
240 x for a picture of labels only (`memory_of_parsed_trees_and_time_of_labels`).

Without it: `.svg` files are images that neither the image viewer nor the Markdown preview can draw.

### `pdf-view`

`.pdf` viewer tab (`hayro` pure-Rust rasterizer, default on): virtualized page column sized from page metadata, background parsing and rendering, bounded LRU page and thumbnail texture caches, zoom controls (`Fit width`, `Fit height` (the tallest page fits the pane height, refitted on resize), `100%`, zoom in/out, wheel/pinch), page number input and prev/next navigation, keyboard navigation while no text field has focus (Up/Down scroll by 40 points, PageUp/PageDown and Left/Right go to the previous/next page (also when zoomed wider than the pane), Shift+Left/Right scroll sideways when the page is wider than the pane, Home/End go to the first/last page; the keys work again as soon as a click on a page or Esc/Enter leaves the page-number field; `pdf::pdf_arrow_keys_scroll_and_turn_pages_unless_typing`, `pdf::arrow_keys_turn_pdf_pages_after_clicks_and_the_page_field`), toggleable virtualized thumbnail strip, dark-mode color invert toggle (hidden in professional mode, which shows pages and PDF embeds in their own colours and keeps the tab's choice for later), and dedicated error/encrypted PDF states. Zoom mode, invert and the position (page plus fraction, so a different window size after a restart still lands on the same page) are saved per tab with the session; the PDF itself is loaded only when the restored tab is first shown.

The Typst preview is the same viewer when `pdf` is on as well: after each compile the engine exports the document to PDF in memory (`Engine::pdf`, on the render worker; 10 A4 pages with math: 8 ms after a 12 ms compile, release) and the viewer loads it from memory, so a `.typ` preview has find, text selection and copy, thumbnails, page input, invert and copy-link like a `.pdf` tab; a click jumps to the source and the scroll map comes from the compile's anchors. A new version keeps the last pages on screen until its own are drawn (no blank frame). Without `pdf` or `pdf-view`, or when an export fails, the preview draws the pages with `typst-render` as before.

Markdown preview engine (Settings > Preview, needs `typst`, `pdf` and `pdf-view`): "Typst (PDF)" previews a Markdown note through this viewer too. After the typing pause the note goes to the `md-to-typst` worker thread (the UI thread only clones the text: 78 KB in 1.3 µs, release; before, the conversion ran on the UI thread: 3.9 ms), which runs `iron_sheets_md::typst_out::to_typst` (the app's own Markdown parse, then escaped Typst markup; 5 016 lines / 78 KB in 3.9 ms, 3.5 ms of it the parse, release) and hands the result to the compiler like a `.typ` note. Every formula is compile-checked once (`Engine::check_equations`, each formula parsed on its own first so a syntax error cannot spill into the next, then all new formulas of a note in one Typst compile, results cached on the worker; 200 formulas: 21 ms cold, 1.8 ms with Typst's cache warm, 17.6 ms with two failing ones, which costs a second compile; dev profile, Typst optimised); one that fails, also a half-typed one, is shown as code and the rest of the note still compiles. Wiki-links and images resolve through the index to root-relative paths; a target outside the workspace folder or missing shows red. Math follows the Math syntax setting (Auto converts a formula only when it looks like LaTeX). Clicks, diagnostics and the scroll map are mapped back from Typst lines to Markdown lines (per source line inside paragraphs, per block elsewhere).

`.typ` files embed and preview like PDFs (needs `typst` and `pdf` too): `![[Doc.typ]]`, `![[Doc.typ#page=2]]` and `![](Doc.typ)` in the Markdown preview, Live and Source boxes, and the hover popup on a `[[Doc.typ]]` link show the compiled page. Ctrl+click on an embedded page (`.typ` or `.pdf`) opens the file at that page (Ctrl+Shift+click or middle-click: in a new tab); a plain click opens nothing: on a Source or Live embed box it puts the caret on the embed's line, on a page Live shows for `![](Doc.typ)` it does nothing (as on a rendered formula; its `</>` button shows the source), in the preview it does what a click does anywhere else there. The page's tooltip says "Ctrl+click to open". Each embedded file is compiled by the Typst engine as its own document (text from the open buffer, else read once in the background), its in-memory PDF goes to the viewer under a key of its own (so an open tab's preview of the same file never fights it over versions); while it compiles the box shows the page skeleton, a file that never compiled shows the first Typst error. Edits in an open tab update the embeds after the compile; an embedded file that is not open is not re-read when it changes on disk. An `![[…]]` embed of a note or file (not an image) alone on its line is a box in the preview even when text sits on the line directly above or below it (no blank line needed); the rest of the paragraph renders as text around it. Images on their own lines stay inline, as in GFM.

Setting "Typst embeds show" (Settings > Preview > Embeds & hover): Pages (default) or Source. Source shows the `.typ` file's text instead of its pages, read-only, in the same places (`![[Doc.typ]]` in the preview, the Source and Live boxes and the `[[Doc.typ]]` hover popup; `![](Doc.typ)` image syntax keeps showing the page). The preview and the hover show it as a ```` ```typst ```` code block of at most 24 lines followed by "… N more lines"; the editor boxes show the file as a read-only nested editor, capped at the box height. A `#page=N` or heading fragment is ignored there. Nothing is compiled. The text comes from the open buffer, else from the embed worker or the prefetch thread (background read); switching the setting re-lays out the embeds (it is part of the embed cache key). ```` ```typst ```` fences in Markdown are coloured by the Typst highlighter with `typst` and `codehl` on. Without `typst`, `pdf` or `pdf-view`, `.typ` embeds always show their source.

A page link copied from a `.typ` preview keeps the extension (`[[Doc.typ#page=3]]`) so it cannot resolve to a `Doc.md`; following it opens the note with its preview at that page.

Without it: `.pdf` files are plain other files and open externally

### `office`

`.xlsx`, `.xlsm`, `.xls` and `.ods` open as a read-only grid: sheet tabs, only the visible cells are laid out, cell text as
the spreadsheet shows it (number and date formats; `.ods` uses the stored text), selection with mouse, keyboard and
the row and column headers, copy as tab-separated text. `.docx`, `.odt` and `.pptx` open in the Markdown preview (headings,
bold, italic, strikethrough, lists, tables, links, pictures, footnotes), so find, zoom and copy with formatting work.
Files load on a background thread and are never written; a damaged, encrypted or oversized file shows the error with
"Open in default app".

Measured 2026-12-23 (`cargo test -p iron-sheets --features office --profile perf --test perf -- --nocapture --test-threads 1 office_perf`): a workbook with 400 000 rows and 8 columns
(12.9 MB) is on screen after 2.4 s, worst frame while loading 1.6 ms; scrolling it takes 0.88 ms per frame (median, p99 1.2 ms);
copying all 3.2 million cells takes 63 ms on the UI thread (27 MB of text). A document of 20 000 paragraphs converts in 48 ms.
Binary size (release, Linux x86-64): 82 094 248 bytes without, 82 940 520 with `office` (+0.8 MiB).

Exact view (Windows, `pdf-view`; `crates/ui-egui/src/office_exact.rs`): a worker copies the file to a temporary folder, and the script
`office_exact.ps1` lets the installed Office export the copy as PDF through COM automation; the bytes go to the PDF viewer and the
folder is removed. One export at a time, macros disabled (`AutomationSecurity`), 2 minutes at most; a cancelled one runs to its end so that Office closes itself; after a failure only the Office
process this export started is ended, and only while it has no window. Limits: Excel shows printed pages, not the grid. When the app is gone, the script removes the folder; the next export
removes one that is older than ten minutes. Measured 2026-12-30 on tiny files: Word 3.9 to 8.9 s, Excel 2.8 to 5.6 s,
PowerPoint 1.9 to 7.5 s, nearly all of it the start of the program.

Without it: these files are plain other files and open externally

### `webview`

browser tabs (off by default: `--features webview`): "New browser tab" (File menu, palette, the empty tab's page) gives a tab with back / forward / reload, an address field (Enter opens; a bare host gets `https://` (`http://` for localhost and loopback addresses); only http and https; anything that is not an address, such as words with spaces or a single word without a dot, goes to the search engine of Settings > Extensions "Search engine": Brave (default), DuckDuckGo, Google, Startpage or Custom with a `%s` address template; the words are percent-encoded, a space becomes `+`; a non-web scheme such as `file:` or `javascript:` is refused, not searched) and "Open in system browser"; Ctrl+Shift+O opens one (rebindable in Settings); the page is drawn by a helper process per tab, which is the same binary started as `iron-sheets --webview-helper` (no setup: `cargo run -p iron-sheets --features webview` is all; wry 0.58; `IRON_SHEETS_WEBVIEW` may name another helper program). Linux: the page is in the tab: the helper paints WebKitGTK 4.1 into a `gtk::OffscreenWindow` (gtk 0.19, `WEBKIT_DISABLE_DMABUF_RENDERER=1`, no overlay scrollbars), compares it with a shared-memory file in `$XDG_RUNTIME_DIR` (memmap2) and sends the changed rectangles; the tab uploads only those into its texture, one texel per screen pixel, and the page is zoomed to the screen's scale. The tab's pointer (move, click, drag, wheel), keys, typed text, input-method compositions (IBus, fcitx; on after a click into a text field: the preedit is drawn underlined at the click, the commit goes to the page as text, a click ends it), paste, copy / cut (Ctrl+C / X) and focus go to the page; select menus are drawn in the tab (arrows, Enter, Escape), the pointer shows links and text fields; the right button opens the tab's own context menu instead of the page's (Back, Forward, Reload, Copy, Select all, Open page in system browser and, over a link, Open link in new browser tab / in system browser, Copy link address; Escape closes it). Measured on this box with a scrolling test page: 0 frames while it is still, a blinking caret or a typed letter sends three 16-pixel-high strips instead of the whole page. Limits: the input method's candidate window sits at the last click, not at the field's caret, and a field reached with Tab gets none; the context menu has no page-specific entries (images, spelling); a file chooser opens as its own dialog, more CPU than a native view (each changed frame is copied twice). When painting offscreen fails (no surface, or WebKit aborts before its window is up) the page falls back to a window of its own: the tab says so and why, with "Show window". Windows: the page is a WebView2 child window inside the tab (in-process wry, no helper; hidden while an egui menu or window covers it; type-checked only, not yet run on Windows). Its bounds are the tab rectangle times egui's `pixels_per_point` (display scale times the app's UI zoom; it used the display scale alone, so with a UI zoom other than 100% the page sat at the wrong offset and size), through the layer's transform, with both edges rounded (`webtab::child_bounds`, unit-tested). With the feature on the binary links WebKitGTK/GTK on Linux, so it needs `libwebkit2gtk-4.1` installed to start at all; cost measured in release on this Linux box: about +30 ms before `main` on every start (145 instead of 12 shared libraries; `--version` 3.7 -> 36.2 ms), the first frame after `main` is unchanged (`--bench-startup`, median of 5: 77.7 -> 73.5 ms), binary 69.3 -> 69.9 MB. The tab shows each state: address field with recent addresses, "Starting browser...", the page title with Loading / Loaded until the first frame, "Browser helper missing" (the path looked at, what it needs; Retry, system browser), "Browser window closed" / "crashed" (Reopen, system browser, Close tab). The helper starts on a thread when the tab is first shown, is told over stdin/stdout JSON lines and ends with its tab; no repaint while waiting or while the page is still. Settings: "Open web links in a browser tab" (default off: the system browser). Browser tabs come back with the session (address only), recent addresses are kept in the config. In a window of its own, on Wayland the compositor places and may refuse to raise it

Without it: no browser code; a browser tab in a saved session shows "Browser tabs are not in this build" with "Open in system browser"

### `terminal`

terminal tabs (default on; `alacritty_terminal =0.26.0`: VT emulation, 10 000 lines of scrollback and the PTY, ConPTY on Windows; pure Rust, Apache-2.0, adds `vte`, `rustix-openpty`, `signal-hook`, `home` on Unix and `miow`, `windows-sys 0.59` on Windows). View > New terminal, the palette, Ctrl+Shift+` or Ctrl+; (the key right of L: Ctrl+Ö on a German layout, which egui reports by its physical key; both rebindable) turns the blank active tab into a terminal or opens a new tab; several can be open and each is a dock tab (split, other window). The shell is `$SHELL` (Unix, else the passwd entry) or `powershell` (Windows), or the program in Settings > Extensions > "Terminal shell"; it starts in the workspace folder of the active note (else the first workspace folder, else the home folder) with `TERM=xterm-256color`, `COLORTERM=truecolor`. A tab's shell starts when the tab is first shown, on a thread (`Session::spawn`); one alacritty PTY thread per terminal reads and parses the output. Its listener sets a dirty flag and calls the app's waker only when the flag flips from clear to set, so a burst of 10 000 output events wakes the UI once until the next frame takes a snapshot (unit test). The frame copies only the visible cells (colours resolved: 16 ANSI, 256 indexed, truecolor, bold as bright plus a double draw, dim, inverse, italic, underline, strikethrough, selection) and only when the flag is set; rows are painted as one galley per run of equal style (egui's layout cache keeps unchanged runs). Keys: text, Enter, Backspace, Tab / Shift+Tab, Esc, arrows, Home / End, PgUp / PgDn, Insert / Delete, F1-F12, Ctrl+letter and Ctrl+symbols, Alt as ESC prefix, xterm modifier codes, application cursor mode (`terminal::tests` in ui-egui). While a terminal has focus the app keymap gives way: only Ctrl+Shift shortcuts (except Ctrl+Shift+C / V) and Ctrl+Tab / Ctrl+Shift+Tab are dispatched (`keys_egui::passes_terminal`), Tab / arrows / Escape stay in the terminal (focus lock filter), Ctrl+C / Ctrl+X (egui Copy / Cut events, decided by the modifiers) send `^C` / `^X`, a Copy key without Ctrl copies the selection, on Windows Ctrl+C and Ctrl+Insert copy and clear the selection when there is one, Shift+Delete (Cut on Windows) is sent as Shift+Delete. Mouse: drag selects, double-click selects a word, Ctrl+Shift+C copies, Ctrl+Shift+V or Ctrl+V pastes (bracketed paste when the program asked for it), the wheel scrolls back (in the alternate screen it sends arrow keys); a program that asks for the mouse (`htop`, `vim` with `mouse=a`) gets clicks, drags and the wheel, and Shift keeps them for the selection (a press the program saw is released to it even with Shift down; the old encoding reports nothing past cell 223); the tab shows the title the shell sets (OSC 0 / 2; at most 80 characters, at most four wake-ups a second and the last title always arrives, no control or direction characters; "Terminal" while it is empty); typing scrolls back to the bottom. A size change resizes the grid and the PTY only when the cell count changes. States: "Starting shell..." until the PTY is up, running, ended ("The shell exited with code N" with Restart or Enter; the last output stays), failed to start (the reason, a pointer to the setting, Retry). Input typed or pasted before the PTY is up is queued and sent once it is (unit test). A start folder that no longer exists falls back to the home folder. Closing one tab while a program runs in the foreground (Unix: the foreground process group of the PTY, `tcgetpgrp` on a duplicate of its descriptor, is not the shell; Windows: the shell has a child process, from a process snapshot, so a program the shell leaves running in the background counts too, as does a shell that is itself a launcher such as Git's `bin\bash.exe`) asks "Close terminal?" first (kittest on Unix, unit test on both); closing several tabs at once asks one time for all of them. Colour queries (OSC 4 / 10 / 11) and the text-area size query (CSI 14 t) are answered. Closing the tab drops the session: `Shutdown` to the PTY thread, which hangs up the shell (SIGHUP) and reaps it; the shell process is gone from `/proc` after closing (unit test and kittest). Terminal tabs are not saved with the session.

Measured (`cargo test -p iron-sheets --profile perf --test perf terminal -- --nocapture --test-threads 1`, this Linux box, 1700x1100 window = 166x60 cells): idle frame with a terminal tab median 0.20 ms, p90 0.26 ms, and 0 of 300 idle frames asked for another frame (no cursor blink, no polling); `yes` with a 140-character line flooding the terminal: frame median 1.27 ms, p90 1.71 ms, max 5.56 ms, every frame repaints while output flows, Ctrl+C stops it at once. Not measured on Windows; there unit tests run a real ConPTY shell (output, exit code, start folder, missing shell, busy check).

Without it: no terminal code, command or setting row (the `terminal_shell` config field stays)

### `collab`

shared notes and folders over the internet, peer to peer (off by default: `--features collab`): the **Collaboration** menu (next to File, also in the palette) has Share note, Share this note's folder, Share folder... (system folder dialog), Join shared note..., Stop sharing or leave this note, and the Live collaboration panel; the file tree's context menu has "Share..." (note or folder) or "Stop sharing" on what you host, a tab's context menu "Share this note" / "Stop sharing" (and, for every file tab, "Reveal in file tree" and "Copy iron-sheets link" without a line). A share gives a ticket to copy; joining makes one folder per share, `<config>/shared/<share>`, shown as a workspace root of that name (removing the root is remembered per share name in `collab_hidden_roots`; adding the folder again forgets it) and opens a note as a new file in it with its own name and extension (plain text extensions such as `.md`, `.typ`, `.txt`, `.csv`, `.json`, `.toml`, `.yaml`, `.tex` and files without one stay as they are; any other extension gets `.txt` appended so nothing runs or renders on double click), a folder with every note at its relative path. Images and PDFs of a shared folder (png, jpg, jpeg, gif, webp, svg, pdf; at most 8 MB each, 500 files, 512 MB) follow the notes one by one, host to guest only, read and written on their own threads; the guest takes a file only when its path stays in the folder, its first bytes fit its extension, and an SVG holds no script, event handler, HTML, entity list or outside link, and never writes over a file it did not create (tests `hostile_images_are_refused_and_never_leave_the_folder`, `svgs_that_run_code_or_fetch_something_are_refused`); internet images stay refused below `<config>/shared`. A folder share takes every text note below the folder (recursive; hidden folders and notes over 5 MB (by size, before reading) and unsafe names skipped; the walk stops at 500 notes; editor backup and temp files are not picked up later) and adds notes the host creates in it while it is shared (seen by the file watcher, so the folder must be in a workspace root); one connection carries all of its notes (frames name the note; the host sends the file list first, the guest checks every path part: no `..`, absolute, drive or device names, hidden or control characters, at most 16 levels; the host answers each note's first sync only while its send queue to that guest has room, so a folder larger than the 32 MB queue still joins). Sharing a folder walks and opens its notes on the UI thread (500 notes of 2 KB: 14 ms, a note added later 38 µs, a watcher event for a note already shared 0.13 µs; dev profile, `sharing_a_folder_of_500_notes_timing`). A shared note stays loaded and synced when its tab closes. Edits merge live through a yrs (Yjs CRDT) mirror (about 3 µs per keystroke on a 100 KB note, 6 µs on 5 MB; notes up to 5 MB), every tab's selection follows a peer's edits, undo takes own edits only; only the host takes in changes on disk. Transport: iroh QUIC (dial by key, relay + hole punching, encrypted) on a tokio runtime built on the first share or join, nothing before; frames are decoded on its threads; no wake-up while a session is idle (0 in 3 s, measured on loopback: listen 4 ms, join + sync 8 ms). The "Live collaboration" panel (a sidebar view like the calendar, dockable in either sidebar or the main area; the panel command, Join and every share bring it to front) has your name, caret colour and the "Animate other people's carets" switch, the share buttons, every active share with its name, path, role (hosting or joined, note or folder with its note count and skipped count), state (starting, waiting with the ticket, connected, host left, host stopped, failed) with Copy link / Retry / Stop sharing or Leave (Delete copy / Keep copy once the host stopped), everyone in it with their colour, the note and line their caret is in (a link that opens it there), a Follow button; each share is one line (name, kind, state) with its buttons and, while hosting, one line under Copy link saying the ticket lets anyone join and edit, holds your IP addresses and is revoked by Stop sharing; a folded Details holds the ticket text (a read-only, wrapped, selectable field) and a folder's notes with who is in each; and the join field; a failure or a host that left also shows a toast with Retry. Its four sections (You, Share, Active shares, Join a share) fold with a click on their heading or Tab + Enter; the folded ones are kept in the config (`collab_closed`, a runtime key, not a setting), and a join link opens Join a share again (kittest `collab_sections_fold_and_stay_folded_after_a_restart`). A join link never joins by itself (`Op::JoinLink`): it fills in the ticket, clears a password typed for another ticket, and the panel names the share and says that joining connects to the host and shares the IP address; Join (or the Password field) has the focus, Enter joins, Esc cancels (tests `a_join_link_only_asks_and_never_reuses_another_tickets_password`, kittests `share_join_edit_and_the_host_leaving`, `a_password_share_joined_by_link_shows_dots_preview_carets_follows_and_asks_at_the_end`). Presence: the peer's selection and caret show in the colour the peer chose (Settings > Extensions > "Your caret colour", sent with the presence so every instance shows the same colour; empty = one of eight colours from a random per-run id). The remote caret is drawn by the local caret's code: same width, glide, trail and blink, a small flag at its top, its owner's name on a coloured label while the pointer is over it, and a bar in the gutter; "Animate other people's carets" off keeps them solid and still (no repaint for them). Also "N people" in the status bar, the people in the window, and a link icon on a shared note's tab and on the file tree row of a shared note or folder (hover on the tab or the icon, and the accessible description: "Shared live by you" or "Shared live by <host>" with the share's name, then who else is in it; the tab's accessible name ends in ", shared live"); sent on connect and on selection change, at most every 50 ms, taken only from connected peers (the host relays each guest's presence to the others and tells them when one leaves); the positions are CRDT positions, resolved once per new presence or peer edit (5 MB note after 2500 scattered edits: 39 µs, making one 43 µs, release) and mapped through own edits; the name is a setting (empty = "Guest" and four hex digits of the random caret-colour seed, so unnamed peers differ). Leave closes the copy's tab without asking, deletes the copy and, when nothing else is left in it, the share's folder and its root; a host that only dropped keeps everything until Leave. Several guests per shared note: the host is the hub and relays each guest's edits to the others (re-encoding a guest's 1-char update costs the host about 0.3 µs on a 100 KB and on a 5 MB note, release, `collab_perf`; before there was nothing to relay; [adr]). A ticket is a password: everyone who has it can edit the note (or every note of the folder) while it is shared; tickets and frames of builds before folder sharing (`iron-sheets-share-1-`, wire version 2) are refused with "from an older version"; this build speaks wire version 8 (version 8 added images and PDFs of a folder; version 7 added the author's id to every update frame and the host's undo notice, see "Per-person histories" under [Change history](#change-history); version 4 added the password proof in the `Hello`, `Ended` frames and presence with the top line; version 5 the chat and comment frames, [adr]; version 6 a host flag in the presence, set only by the host itself: the host clears it on every presence it takes from a guest): a version 3 to 7 guest is refused with "this share needs a newer version of iron sheets: update it to join" (read before the whole hello, no wait), and an older host's refusal shows as "the host runs an older version of iron sheets"; Stop sharing is the only revoke (Retry keeps the ticket valid, sharing a closed note again makes a new one). The host checks the ticket's token in the first frame of every connection (5 s, nothing else is read before), answers a state vector once per connection and drops a peer that does not read. Privacy: the peer sees the name set in Settings ("Guest 1A2B" when empty: four hex digits of the random seed, never the OS user name) and where your caret is; the ticket carries the host's endpoint id and its LAN and public IP addresses; with the default (n0) setup the endpoint is published in n0's DNS and n0's relays carry traffic they cannot read; there is no network use except after Share, Join or Retry. Optional password per share (typed in the panel before sharing; the ticket says a password is needed, the join field then asks for it): both sides derive `K = PBKDF2-HMAC-SHA256(password, "iron-sheets pw v1" + note id, 600 000 rounds)` with `ring` (already in the tree through iroh's TLS; 145 ms in the test profile, on the network runtime's blocking pool, never the UI thread) and the guest sends `HMAC(K, keying material exported from this QUIC connection || "guest")` in its hello, so a recorded proof is useless on another connection; the host checks it in constant time; a password needs at least 8 characters (the panel says so and the share is refused); wrong passwords are limited by a global back-off: 10 wrong passwords within a minute block every password attempt for 1 minute, the next block lasts 2, then 4, ... up to 64 minutes, and a guest let in with the right password resets it ("too many wrong passwords: wait a minute"; a guest keeps one endpoint id per app run (random, made on its first join; it also holds its presence id, see "Per-person histories" under [Change history](#change-history)), so the per-id limit of 3 a minute slows a guesser until it restarts the app); a wrong password removes the guest's empty copy and puts the ticket back in the join field with the reason (joining with the password over iroh on loopback: 124 ms including the guest's derivation). A ticket is `iron-sheets-share-3-` and base64url (no padding) of note id, token, flags, name and the host's postcard `EndpointAddr`: 260 characters for a typical ticket (relay URL, two IPv4 and two IPv6 addresses, a 16-byte name) instead of 380 as hex (`a_typical_ticket_is_short`); hex tickets of 0.7 (`iron-sheets-share-2-`) still join. An `iron-sheets://join?ticket=...` link (Copy link; also `iron-sheets:join?...`, `join/?`, any letter case, a percent-encoded ticket, `ticket=` anywhere in the query) pasted into the join field becomes its ticket; opened (a click in the preview, Ctrl+click in the editor, the command line, or the registered link handler handing it to the running app) it fills in the join field and asks (the panel names the share and says that joining shares the IP address; it never joins by itself) (kittest `share_join_edit_and_the_host_leaving` joins through the link handoff, `a_password_share_joined_by_link_...` by a preview click and an editor Ctrl+click). Without the `collab` feature such a link says that this build has no live share. When the host stops, guests get an `Ended` frame before the connection closes (the iroh writer finishes its stream and waits up to 2 s for it to be read) and are asked to delete or keep their copy ("Always do this" stores Settings > Extensions > "When a host stops sharing": Ask / Delete the copy / Keep the copy); a guest whose connection only dropped keeps the Retry toast. A note of a folder share that closes on the host (deleted, closed by force) ends only that note: the host drops it from the share and tells the guests (`Ended(id)`), the rest keeps syncing. Follow: a peer's presence also carries the first line shown in their active tab when it is the shared note; Follow (panel) opens the note they are on in the active tab and keeps the shown panes (Source/Live: editor, Preview: preview, Split: both) on them: their top line after they scroll, their caret line whenever it moves (scrolled to a third of the view only when it is out of view, `session::follow_offset`), re-applied whenever the view drifts from that target (a view switch, a layout that settles, a tab restore), and it follows note switches, until you scroll (wheel, a press or drag on the scroll bar, touch drag), type, click or move the caret yourself (`PaneScroll::touched`, now set by input only, not by layout moves), switch the tab, press Esc, click "Following ..." in the status bar or Stop following; it ends with a status message when they leave or when their note does not open within 2 s. Edge tags: a peer in the same note whose caret is above or below the editor's view gets a tag with their name in their colour at the top or bottom edge of the editor (right-aligned, several side by side); a click scrolls their caret to the middle (your own caret and selection stay) and stops following; the colour dot in the panel's list does the same as that link: it opens the note at the peer's exact caret (kittest `the_preview_shows_peers_and_following_and_the_dot_reach_their_exact_caret`) (`OpenHit` with their line and column, so a note in Preview scrolls there too, also when it was not open). The Markdown preview has the same edge tags (by the caret's block) and scroll-bar marks, and paints peers' selections in their colour (30 %); Typst previews show no carets, see the issue. Following also scrolls sideways: a wide code block or table in the preview scrolls to the followed peer's caret once per caret move, the editor without line wrapping does too. Setting "Mark other people's carets on the scroll bar" (Settings > Extensions, `collab_scrollbar_marks`, off by default): a 7 x 3 px mark in each peer's colour on the editor's and the preview's scroll bar at their caret's share of the note height. Both use one caret lookup per peer per editor frame and only while someone is in the note. Quitting the app while hosting ends every share like Stop sharing: `session::shutdown` sends `Ended`, drops the links and waits at most 300 ms (`EXIT_BUDGET`) for the iroh tasks to flush; a host connection closed because its share ended (also on quit) carries the close reason `ended`, which a guest takes as `Ended` even if the frame itself did not get through (host quit over iroh on loopback: exit 5-30 ms, the guest knew 2 ms later, `a_host_quitting_over_iroh_ends_the_share_within_the_exit_budget`); a connection that only drops still shows the Retry toast. Presence dots: up to four dots in the peers' colours on the tab and the file tree row of the note they are in (from data already polled, no extra work while nobody is connected). Other people's carets also show in the Markdown preview, mapped from source to preview like the own preview caret (Settings > Extensions > "Show other people's carets in the preview", on by default because it costs one block lookup per peer per preview frame and only during a session; selections are drawn whatever the setting). Adds iroh + tokio + ring (about 110 crates to the lock; a release spike binary with iroh is 12 MB stripped); the Windows check needs the clang-cl environment below (ring)

Chat and ephemeral comments (wire version 5, [adr]): each share has a Chat section in the collaboration panel (Enter sends, Shift+Enter is a new line; name, caret colour and local time per message; the list is virtualized with cached row heights, only visible rows are laid out; the newest 500 messages are kept in memory, never on disk; a red count on the panel's sidebar icon and on its dock tab while the panel is not shown). Comments: select text in a shared note, right-click > Comment or palette "Comment on the selection", type it in the panel; the range is two yrs `StickyIndex` positions, highlighted in the author's colour in Source, Live and the Markdown preview (whole blocks there) with a margin marker (hover: the text, click: opens it in the panel), with a thread (Reply) and Resolve (removes it for everyone); comments live only while the share runs (the host sends its comments to every new guest; a guest drops them when the host stops). PDFs are not sent, but highlights and comments on a PDF (PDF context menu: Highlight / Comment, anchored to page + rectangles in PDF points) reach everyone in the share who opens a PDF with the same SHA-256 (hashed on a thread when a PDF is shown during a share). Limits per guest connection: 10 chat/comment frames a second (the guest checks the same limit and caps before sending and says why), texts 2000 bytes (controls and bidi controls removed), 100 comments per note or PDF, 50 replies, 2000 notes per share; a sender id held by another connection is refused and the host stamps every note with the name and colour of the sender's presence; only a comment's author or the host can resolve it. Numbers (release): 100 comments are mapped through an edit in 21 µs, plus their lines from the note's line index (18 µs with 100 comments at the end of a 5 MB note while the index is current, as the editor keeps it; 2.4 ms when the index of a 1 MB note has to be built first); the panel reads the stored line per frame (100 comments at the end of a 5 MB note: 0.1 µs, before: a prefix scan per comment per frame, 293 ms); placing comments from their CRDT positions when they arrive costs 1.3 ms each on a 1 MB note that is one CRDT block and runs at most 2 ms per frame (the 100 comments of a join show over about 60 frames, 117 ms in all); the PDF marks are rebuilt only when a share's comments change (one shared tooltip per comment); a guest's own message or comment appears with the host's echo; iroh loopback: join, one chat message and one comment in 15 ms (debug). `placing_100_comments_on_a_1_mb_note_timing`, `comment_lines_at_the_end_of_a_5_mb_note_timing`, `iroh_on_loopback_carries_chat_and_comments`.

Without it: no CRDT or network code

### `plugins`

sandboxed WASM plugins (off by default: `--features plugins`). Plugin manifests (`<config>/plugins/<id>/plugin.toml`, parsed in `core::plugins`, not feature-gated) and the host core in `app-core/src/plugins/` (wasmi 1.1, the interpreter typst-library already links): a module is validated on load, may import only `iron.args`, `iron.reply` and `iron.host`, runs with a fuel budget per call (`FUEL_PER_CALL` = 190 M, about 250-270 ms), 64 MB of memory, 100 000 table entries, one memory / table / instance; events and replies are JSON (1 MB each), every guest number is checked (decoration ranges inside the text, on char boundaries, sorted, disjoint; caps of 10 000 decorations, 5 000 panel rows, 200-char toasts) and any trap or bad reply fails the plugin with its reason. `ADR.md`.

Slices P2 + P3 are in (`app-core/src/plugins/{module,worker}.rs`): the module `plugins` (toggle Settings > Plugins > Plugins, on by default when the feature is built) owns one host thread, started after the first frame, that lists `<config>/plugins` and parses the manifests only; a plugin is compiled and instantiated on its first event (its `Start` first). Approval: a plugin runs only when `config.plugins[<id>]` (a `PluginGrant { enabled, read, write }`) is enabled and grants at least the permissions its manifest asks for, so a new plugin or one that asks for more waits; one toast per session says "N new plugins" with Review (opens Settings > Plugins). That page lists every plugin folder with name, version and state (not approved, enabled, disabled, failed: reason, slow: last call over 100 ms), Enable / Ignore for a new one, Enabled and permission checkboxes, Retry, Open folder, the last 20 log lines, and Reload / Open plugins folder ("No plugins in <path>" when empty). The manifest's commands become palette rows (the plugin's name as the hint) and run as `Command::Plugin { id: "<plugin>/<cmd>" }`; toasts show as "<plugin name>: text". Save, doc changed (300 ms debounce, newest version per path) and file changes (1 s debounce, `IndexChanged { generation }` = count of change batches) reach only enabled plugins that subscribe; nothing is queued to the thread when none does. A trap, out of fuel or bad reply drops the store, hides its commands and shows "Plugin X stopped: reason" with Retry; retry and reload are manual only. Host requests: `log` works for every plugin, read requests are denied without the read grant (answered since P4, below); without read, events carry no paths. Idle: the thread blocks on `recv()` and wakes 0 times in 3 s with an enabled plugin (unit test); no thread when the feature or the toggle is off. Palette commands "Plugins: reload" and "Plugins: open folder".

Measured (release-speed `perf` profile, this Linux box, `cargo test -p iron-sheets-app-core --features plugins --profile perf --lib plugins::tests::measure -- --ignored --nocapture`, medians): instantiate a 194 B module 47 µs, a 214 KB module 2.0-2.3 ms; empty call (encode event, call, decode and check the reply) 0.37 µs; 1 KB event echoed back 1.2 µs; a 50-paragraph decorate batch with the WAT fixture (scans the event byte by byte in the guest) 0.16-0.19 ms; an endless loop uses up the 190 M fuel of one call in 269 ms (134-142 ms per 100 M over two runs). Binary size (release, fat LTO, stripped, Linux): the minimal build grows 16 397 888 -> 16 404 688 bytes with `plugins` (+6.8 KB: nothing calls the host yet, so LTO drops wasmi); a probe binary that loads and calls one plugin through app-core grows 287 800 -> 1 439 064 bytes (+1.15 MB), the cost to expect in the minimal build once P2 calls the host. The default build already links wasmi through typst-library; its delta was not measured (two more fat-LTO default builds).

Slices P4 + P5 are in. Read requests (with the read grant): `read_note` answers the saved text of a note inside the workspace roots (CRLF and BOM normalised, at most 4 MB), `list_notes` the indexed notes (optionally under a folder) with their titles, `links` / `backlinks` the resolved, deduplicated paths; the index is read with `try_read`, so a busy indexer answers "unavailable" and is never waited for; a path outside the roots is denied. Writes (with the write grant): a reply's `edits` to one note become one transaction, one undo step, applied only when the version still matches and the note has no unsaved changes (else dropped with a log line); `insert` types at the caret; `create` makes a new note from a plain file name (never overwrites, picks `Name 1.md`) and opens it; `open` (read) opens a note at a line. A denied field is a log line in Settings > Plugins. Decorations (`decorate = true` + read): the editor asks only laid-out, non-empty Markdown paragraphs; the answer is cached by paragraph text, so an edit asks its paragraph again and nothing else (unit test and kittest); all queued paragraphs of a wake-up go to a plugin in one `Decorate` event (at most 64 paragraphs / 256 KB); squiggle (red), underline (link colour) and highlight (the `==mark==` background) are painted, also overlapping, and only the paragraphs whose answer arrived are styled again. Cost, perf profile, 100 KB note in Source, 40 keystrokes, four interleaved runs on a busy machine, plugins module off vs. the decorate fixture on (every paragraph decorated): keystroke frame median 0.83 / 0.79 / 0.81 / 0.75 -> 0.83 / 0.83 / 0.84 / 0.85 ms (+0.04 ms on average); the next frame, which styles the answered paragraph, 0.36 / 0.30 / 0.31 / 0.27 -> 0.58 / 0.57 / 0.58 / 0.57 ms; one paragraph asked per keystroke (40 of 40). Before decorated paragraphs stopped counting as pending, every answer restyled all decorated paragraphs on screen: next frame 0.23 -> 1.04 ms on a quiet machine (`cargo test -p iron-sheets --features plugins --profile perf --test perf -- plugins_perf --nocapture --test-threads 1`).

Slices P6 + P7 are in. Panel: each reply's `panel` (title, up to 5 000 rows of plain text, each optionally opening a note or running one of the plugin's own commands) replaces that plugin's section in the sidebar view Plugins (palette "Show plugins"); a row with neither sends `panel_row` to a `panel` subscriber. Sections: every approved, enabled plugin that subscribes to `panel` or has sent one; designed states for loading ("Reading the plugins folder..."), none ("No plugin panels" with a link to Settings > Plugins), a section not filled yet ("No rows yet"), a failed plugin (its reason with Retry) and a dead host thread (Reload). Opening the view starts the `panel` plugins that have not run yet. Rows are checked on the host thread (paths resolved inside the roots, needs read; commands must be declared) and again on click; a click on a panel the plugin has since replaced is dropped. Arrow keys / Home / End / Page keys move over rows that do something, Enter runs, Esc returns to the editor. Lines are mapped from sections on the fly, nothing is copied per frame, so only visible rows are laid out: two plugins with 5 000 rows each (10 002 lines), test profile, harness frames: 1.00 / 1.08 ms per scrolled frame, 0.79 / 0.92 ms still, against 0.68 / 0.53 ms for the Files view of the same window scrolled (two runs; `cargo test -p iron-sheets --features plugins --test it plugins::plugin_panels -- --nocapture`). Sample plugin `plugins/sample-wordcount/` (own cargo workspace, no dependencies) and the author guide [plugins.md](plugins.md); its kittest is `#[ignore]` (needs the `wasm32-unknown-unknown` target). Security pass: on Windows the config-dir check now folds case, trailing dots and spaces, and refuses 8.3 short names and NTFS stream names below a root.

Chess plan slices P1-P4 are in. Panes: a manifest's `[[panes]]` become palette rows that open a dock tab (`Tab.pane = "<plugin>/<pane>"`, saved and restored with the session; designed states for plugins off, loading, missing, not enabled, failed with Retry, waiting) whose content is the plugin's `pane` reply: a panel plus an optional grid (`cols` up to 64, up to 4 096 cells of at most 8 characters, `#rrggbb` colours, `dot` / `ring` / `frame` marks), drawn as square cells that fill the pane, click or arrow keys + Enter send `panel_cell`; a click on an older grid of the same shape still counts, one on a grid of another shape is dropped. Pane grids use a 6 KB subset of Noto Sans Symbols 2 (OFL-1.1) for the chess glyphs U+2654-265F, added as last fallback to the UI and text font families with the `plugins` feature. Live text: `read_note` with `"live": true` answers the open buffer and its version (the host sends each open note to the plugin thread once per version while a plugin with `doc_changed` + `read` runs), an `edits` reply from such a read applies to a note with unsaved changes (also a shared one), and `doc_changed` then covers every open note; `[events] doc_changed_ms` (at least 50) shortens the debounce. Sample `plugins/sample-chess/` (shakmaty 0.30.1 without the 694 KB magic tables, wasm 125 534 B): board, legal-move dots, last move / selection / check tints, promotion choice, mate / stalemate / insufficient material / threefold / fifty-move ends, resign, flip, new game; the game is the PGN of a ` ```chess ` block, every move a small edit of it (comments, NAGs and variations stay as written), so two peers of a collaboration share play on one note and an illegal text shows as an error. Measured (perf profile, this Linux box, `cargo test -p iron-sheets-app-core --features plugins --profile perf --lib measure_sample_chess -- --ignored --nocapture` after the app's `sample_chess` kittest built the wasm; medians): load + `start` 1.92 ms; a selecting click 0.51 ms, a moving click (replay the PGN, validate, write the edit, new 64-cell grid) 0.57 ms, plugin call plus reply check, native equivalent about 12 µs. In the test profile (wasmi at opt-level 0) the same calls take 40 / 14 / 16 ms. Harness frames (test profile) with the 8x8 grid pane shown: 0.84 / 1.23 ms against 1.00 / 2.26 ms for a note in the same window (two runs, busy machine; `cargo test -p iron-sheets --features plugins --test it plugins::a_plugin_pane -- --nocapture`).

One API for Source, Live and Preview (`api_minor = 1`): the `decorate` answer for a source line is applied on every surface; the preview asks the same lines with the same skip ranges (cache hits when the editor asked first), maps each span through the block's source chunk and the caret mapping (`hit_rects`) to rectangles, and caches them per block layout and decoration generation (redone only while an answer is pending and the host's epoch moves); `highlight`/`bg` paint under the text, underline, squiggle, strikethrough, border, glow, inline tags, glyph replacement and `tooltip` over it, `fg` repaints the covered glyphs; `bold`/`italic` stay editor-only. `DecoSpan.surfaces` limits a span to surfaces, context menu `target` takes `source`/`live`/`preview` (`all` now includes the preview's menu), events carry `surface`, and `EditorSnapshot.surfaces` lists every surface painted this frame (headings, code blocks, callouts, caret in window coordinates; the top-level fields mirror the first, so Preview mode gets preview data). Cost, perf profile, 334 paragraphs with 3 decorated ranges each (1 002 ranges) in Preview, 1100x720, four interleaved runs, plugins module off / decorate fixture on: before (preview not decorated) still frame median 0.17 / 0.18 / 0.18 / 0.18 ms, page jump 0.19 / 0.18 / 0.18 / 0.18 ms; after, with every visible range painted (asserted: the preview mapped blocks), still frame 0.19 / 0.22 / 0.19 / 0.22 ms, page jump 0.19 / 0.23 / 0.19 / 0.23 ms, first frame that maps a new page's answers 0.20 / 0.26 / 0.20 / 0.28 ms median (off / on / off / on) (`cargo test -p iron-sheets --features plugins --profile perf --test perf -- perf_preview_decorate --nocapture --test-threads 1`). One 2000-line fenced code block in a 178 KB note (`perf_preview_decorate_long_code_block`, scrolled through the block, off / on): frames while the answers arrive max 28.9 / 30.0 ms (the off run's max is the block's layout); mapping the block again (decoration cache dropped, layouts and answers cached) 3.96 ms median; idle frame 0.20 / 0.28 ms. Skip ranges are taken once per block (one highlighter lookup over the block's lines, split per line). The preview maps at most 512 spans per block.

Without it: no WASM host in app-core; `core::plugins` still parses manifests (no new dependency)

### `graph`

graph view of notes and links ("Open graph view", View menu and palette; also the sidebar view "Graph"; guide: [guide.md](guide.md#graph-view)). Model (`crates/app-core/src/graph.rs`): one node per indexed note, an edge per resolved wiki or Markdown link (deduplicated, undirected), optional nodes for linked non-note files and unresolved targets; filter terms (name part, `tag:x` / `#x` with sub-tags, `path:x` on "root folder name/folder"), orphans, local mode (breadth-first from the active note, depth 1-3); colour = first matching colour group (Settings > Extensions > Graph view, `query #rrggbb` per line), else a fixed palette colour hashed from the first tag (`tag_color`, case-folded); the group (or first tag) is also the cluster for tag gravity. Layout (`crates/core/src/graph.rs`, no dependency): velocity Verlet with d3-style cooling (alpha 1 -> 0.002 in about 300 steps, stop below), Barnes-Hut repulsion (quadtree over contiguous index ranges, theta 0.8, rayon over nodes), degree-weighted springs, centre gravity and optional per-group gravity; deterministic for a seed (phyllotaxis start), unit tests for energy decay and settling, Barnes-Hut vs. the exact sum (relative error < 10 % at theta 0.8, < 2 % at 0.4, exact at 0), determinism, pins, coincident points and group gravity. The layout runs on its own thread (`graph-layout`, with its own rayon pool of up to 4 threads, so it never queues behind the indexer): it builds the model from the index on a `Build` (only the last `Build` of a batch of messages), keeps every node's last position and pin by path for as long as the view lives (also nodes a filter hid; new nodes start at their neighbours' centre), reheats only when nodes or edges changed (alpha 0.3, 1.0 for a fresh layout), runs 12 ms slices and puts positions and pins (`Arc<[[f32; 2]]>`, `Arc<[bool]>`) into a one-slot mailbox at most every 33 ms, waking the UI only while the view was drawn in the last 500 ms; once settled it blocks on its channel, unless Settings > Extensions > "Graph: always animate" (`graph_animate`, on by default) is on: then, while the view was drawn in the last 500 ms, it runs one `Layout::drift` step every 16 ms and sends the positions: the simulation held at the warmth of a drag (alpha 0.1) with a slow, smooth push per dot (a sine of time, 0.2-0.45 rad/s, random phase per dot), so neighbours pull each other along as when a dot is dragged; the layout counts as settled again after each step, so the view never shows as busy (unit test `drifting_moves_a_settled_layout_smoothly_but_keeps_its_shape_and_place`: 3000 steps at 60 Hz on a 12-ring keep the centre within 5 units and every link within 0.5-1.5 of its rest length, move a dot 18 units, at most 0.06 units a step). The view eases every dot toward its newest position each frame (exponential, rate 20/s) and repaints every frame while the graph is shown, so the motion is smooth at any refresh rate; the mesh is rebuilt every frame then. Hidden, the worker blocks on its channel and the next draw wakes it (`an_animated_graph_keeps_moving_while_shown_and_rests_when_hidden`). Pins and releases name the note by path, so a rebuild during a drag pins the dragged note; pinned dots get a ring. A workspace switch (a new index) drops the worker and starts over with the new index. The view sends a `Build` when its options change (the filter field 150 ms after the last keystroke) and 300 ms after the index generation stopped changing (typing that does not change links moves nothing); it draws edges (thin quads) and nodes (8-segment discs) culled to the view into one `egui::Mesh`, cached while positions, pan, zoom, hover, drag and the theme colours are unchanged; labels only when zoomed in (zoom >= 1.4, or 40 or fewer dots in view; at most 300) and for the hovered dot's neighbours. States: "Indexing notes...", "Laying out the graph...", no folders, no notes, no match for the filter, no open note (local), no links (orphans off), "No links between these notes yet" over a linkless graph, worker failure. Idle: 0 repaints once settled with "always animate" off; with it on, one repaint per display frame while the view is visible and none when it is hidden.

Measured, synthetic workspace of 5 000 notes with 4 random wiki-links each (19 990 distinct links, 12 tags), harness window 1100x720 (the graph tab gets a 30 % split), perf profile, machine shared with two other builds (`cargo test -p iron-sheets --profile perf --test perf -- graph_perf --nocapture --test-threads 1`), two runs: first snapshot 31 / 78 ms after the command, settled 2.1 / 3.8 s (shown moving all along); frame median without the graph 0.19 / 0.28 ms, with the layout running 3.0 / 3.4 ms, settled with the whole graph in view 1.8 / 1.3 ms (with the mesh cache; 2.7 ms before it, one run), pointer moving over a node (mesh rebuilt for the highlight) 3.6 / 3.4 ms, zoomed in with labels 0.49 / 0.43 ms. Layout alone (`cargo test -p iron-sheets-core --profile perf --lib graph::tests::measure -- --ignored --nocapture`, same graph shape): 301 steps to settle, 6.5 ms per step single-threaded, 2.65 ms per step with rayon; the exact O(n^2) repulsion once: 34-36 ms. After the review round (own rayon pool for the layout, one-slot mailbox, pins by path, pinned rings, theme colours in the mesh key), one run on a quieter machine: first snapshot 40 ms, settled 1.2 s; frame medians without the graph 0.26 ms, layout running 1.49 ms, settled 0.64 ms, hover 1.21 ms, zooming 0.52 ms, zoomed in with labels 0.37 ms (the runs above and this one are not comparable in load; no regression is visible). "Graph: always animate" (same test, one run, frames 33 ms apart so each one gets a new snapshot, whole graph in view): frame median 1.16 ms (p90 1.35) with it on, 0.60 ms (p90 0.76) with it off; the rest of that run, animate on: without the graph 0.17 ms, layout running 0.58 ms, settled back-to-back 0.40 ms, hover 1.13 ms, zooming 0.56 ms, zoomed in 0.26 ms. These numbers are from the first version (a random kick every 33 ms, no easing); the smooth version steps every 16 ms (2.65 ms per step with rayon at this size) and repaints every display frame, not measured yet.

Without it: no graph view, command or sidebar view; the core layout code is still compiled (no dependency) and the `graph_*` config fields still load

### `system-fonts`

lazy system fallback fonts: CJK, Arabic, Hebrew, Indic, ... are found among the installed fonts when a note first shows such a character (not before; monochrome symbols and colour emoji too: egui 0.38 draws `COLR`, `CBDT` and `sbix` glyphs, so emoji show in colour in the editor, preview, tree and tabs, ZWJ sequences, skin tones and flags as one glyph; a missing font shows one status message and tofu; Linux needs e.g. Noto CJK and Noto Color Emoji installed; adds fontique)

Without it: those characters show as boxes

### `i18n`

German interface text and Settings > Appearance > Language (Automatic, English, Deutsch; live, no restart).
Automatic is the system language (`sys-locale`, read once, only when Automatic is in use): German for `de*`, else
English. Project Fluent catalogues `crates/app-core/lang/en.ftl` (generated from the sources) and `de.ftl`;
how to translate: [translating.md](translating.md).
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
2 ms the backend decision allowed: [issue]. Harness startup (creation and settle, best of 5,
`cargo test -p iron-sheets --test it i18n::startup -- --nocapture`): English 8.1 / 8.8 ms, German 8.3 / 8.7 ms (two runs), the same within noise (the German run builds its table only in the first of the five rounds). Binary: Fluent adds about
315 KB (spike, fat LTO; the app's own release delta was not measured).

Without it: English only; no catalogue, Fluent or `sys-locale` code; no Language row (the `language` config field
stays and is ignored)

### `opinionated`

An alias, not a capability: `cargo build -p iron-sheets --release --no-default-features --features opinionated` builds
the release's third variant: `typst`, `pdf`, `typst-packages`, `ui-egui`, `font-lilex`, `calendar`, `spell`,
`spell-download`, `mermaid`, `d2`, `codehl`, `wayland`, `x11`, `accesskit`, `image-extra`, `system-fonts`, `i18n`,
`pdf-view`, `updater`, `svg`, `collab`; that is the default set minus `terminal` and `graph`, plus `d2` and `collab`.
It also sets the app-core marker feature `opinionated`, so the updater of that build fetches
`iron-sheets-opinionated-<target>` (a build with every optional module still counts as `full`). `system-fonts` stays in:
it is the only source of CJK, Arabic, Hebrew, Indic, ... glyphs and colour emoji (see `system-fonts`); without it those
show as boxes, and the bundled fonts could only replace it by adding tens of MB of Noto fonts. It is not in the `ALL`
list of `scripts/check-features.sh`: as an alias inside "all but X" it would turn X back on. Release assets:
[release.md](release.md); binary size not measured.

### Windows installer (MSI)

Not a cargo feature: `packaging/windows/iron-sheets.wxs` (WiX 5) packs the release exe of the `default` and
`opinionated` Windows builds into a per-user MSI (`%LOCALAPPDATA%\Programs\iron sheets`, Start menu entry, "Open with"
for `.md` / `.markdown` / `.typ` / `.txt`, the `iron-sheets://` handler with the keys of `crates/app-core/src/applink.rs`,
uninstall asks "Delete configuration?", default No). Use: [guide.md](guide.md#install-on-windows). Built in CI.

## Binary size

Compile times of the dev build (`scripts/build-times.sh`, default features, 12 cores, before -> after on the same day):
cold 167 -> 139 and 141 s. Nearly all of it comes from `opt-level`: 15 dependencies that are not hot in a dev run went
from 3 to 1, and 27 plus `syn` from 1 to 0 (the UI suite takes 191 s either way). Build after an edit in ui-egui:
5.0 and 6.2 -> 4.4 and 4.5 s (identical code folding now only links release builds, 0.23 s per dev link); in core 6.5,
md 4.1, typst-engine 4.2, app-core 3.9 s, unchanged within noise. Tried without gain: hot crates at `opt-level` 2 with
16 codegen units; `syn` as a direct dependency so that D-Bus shares the proc-macro build (Cargo warns about it on every
build). `hint-mostly-unused`, the parallel frontend and Cranelift need nightly.

Release binary size (Linux, default features, stripped): 61.15 MB with the release profile (fat LTO). `crates/app/build.rs` links Linux release builds with packed relative relocations (RELR, `.rela.dyn` 2.5 MB -> 50 KB) and identical code folding (lld, rustc's default linker there since 1.90), and the root `Cargo.toml` builds cold crates (PDF export, bibliographies, Typst plugins, package download, D-Bus / screen reader, dialogs, clipboard) with `opt-level = "s"`; measured with thin LTO: 78.51 -> 75.11 (RELR) -> 72.46 (ICF) -> 70.03 MB (cold crates). The Linux binary needs glibc 2.36 or newer at runtime (RELR).

`[profile.release-min]` (root `Cargo.toml`, opt-in: `cargo build -p iron-sheets --profile release-min --no-default-features --features ui-egui,wayland,x11`) is the release profile with `opt-level = "s"`, meant for builds without Typst. Its size against `release` is not measured yet (the shared build disk had 20 GB free; two fat-LTO builds were not started).

## Measurements

### Wiki-link completion

The `[[` popup lists notes (without extension, or with extension when a note stem collides with a non-note file) and every other indexed file (with extension, folder dimmed); a name that exists twice is inserted as its path from the root, the way link resolution finds it again. It opens only on typing edits (`completion_on_type`, default on) or explicitly via `Ctrl+Space` (`editor.complete`), never on pure caret movement; `Ctrl+N`/`Ctrl+P` always navigate the popup, and `completion_arrow_keys` controls whether `Up`/`Down` navigate the popup or move the caret and dismiss it. Candidates are stored in a compact `CandIndex` (`masks: Vec<u64>` character presence bitmasks + lazy `dir`/`insert` materialization in `to_item()`) and rebuilt once per index generation without a hash map; an empty query takes the first `LIMIT` (50) pre-sorted items in O(1) without scanning or ranking, and `Wiki::popup` virtualizes visible rows with `ScrollArea::show_rows`.

Markdown link targets (2026-12-19): inside `[t](`, `![t](` and `[t](<` the same popup (same candidates, ranker and worker; the query is the last path component) inserts the path relative to the note's folder (`relink::rel_path`, joined with the root the picked file was indexed under, no file system access), percent-encoded like the link updater (`%20` for spaces) or raw inside `<...>`, replaces the rest of the target up to the next space or `)`, and closes the `)` (or `>)`) unless it is already there; after `#` it lists the headings of the linked file (or of the note itself for `(#`; nothing for a file that does not resolve) and inserts the GitHub anchor (`heading_anchor`). A target with `:` (URLs) opens no popup, nor does one with a quote after a space outside `<...>` (a title).

Folders (2026-12-22): the popup offers folders (`name/`); accepting one keeps it open for that folder. A typed `folder/` restricts the list to the direct children of that folder (Markdown: relative to the note; `[[`: from the root, `./` and `../` from the note, else any folder whose path ends that way), taken from the candidate list, no file system access. Tests: `a_typed_folder_lists_only_that_folder_and_a_folder_row_opens_it`, `a_big_workspace_lists_a_typed_folder_in_the_background`, `md_embeds::accepting_a_folder_keeps_the_list_open_for_it`.
Measured 2026-12-22 (perf profile, shared machine, before / after interleaved, three runs each): 1M files, cold `[[` ready 0.28-0.30 -> 0.33-0.34 s and build after the lock 0.45-0.46 -> 0.49-0.50 s, both on the worker (the folders are collected in the same parallel chunks as the files; 0.44-0.49 s on one thread); 50 000 notes `refresh_cands` 28-30 -> 38-40 ms, also on the worker; UI-thread worst frame unchanged (51-66 -> 52-56 µs).

Callouts, front matter, emoji and snippets (2026-12-23): `crates/app-core/src/editor/surfaces.rs` finds the context on the caret's line and gives the popup a fixed list, before the index lock is touched. No list is a setting; emoji come from the `emojis` crate comrak already uses. A key at the end of a 5 MB note costs 0.03-0.07 ms in the model (`fixed_list_cost_in_a_5mb_note`, dev profile, half of the calls with the popup open), the tag popup 0.06 ms.

Headings, block ids and footnotes of the note itself (2026-12-31): `[[#`, `[[#^`, `(#` and `[^` take their list from the text in the editor (`surfaces::in_note`), not from the index, so a new or changed note completes too; links to a heading of an open note are looked up in its text as well. Per key in a 5 MB note while such a popup is open: headings 2.1 ms, footnotes 3.3 ms (`fixed_list_cost_in_a_5mb_note`, perf profile); nothing otherwise. Headings of other notes come from the index; their block ids are not offered. After a second `#` the list is the section below the heading named before it (`surfaces::headings`, the same `heading_index` that follows the link). `[[##` ranks the headings of every indexed note (`all_headings`): inline up to `SYNC_MAX` files, above that on `wiki-complete` under the index read lock, without a copy of the headings (no cache format change). Measured (2026-12-31, Windows, perf profile, 50 000 notes; before / after interleaved, two runs): unchanged paths show no difference beyond run-to-run noise (cold `[[` ready 83 and 74 -> 70 and 57 ms, prefetched first frame 1.7 and 0.9 -> 1.5 and 0.8 ms; `[[Note#` key to list 1.8-8.2 -> 1.9-3.1 ms, `heading_completion_key_to_list_50k`); `[[Note#Heading#` had no list before, now 1.9-2.7 ms. `[[##` over 200 000 headings (`heading_search_time_at_50k_notes`, model and worker without a frame, one run): list ready 19-39 ms after the key, longest UI-thread call 0.34 ms.

Footnotes in the preview (2026-12-31): a definition carries the number of its references (`ContainerKind::Footnote`), `None` when nothing refers to it or an earlier definition has the same name. `^[inline]` footnotes are blocks after the last line of the note.

Typst preview, files on disk (2026-12-23): the compile worker keeps time and size of every file a document read (included
files, images, data). When the folder watcher reports a change, a thread compares them once and the preview compiles again
only if one differs; without a watcher report nothing runs.

File tree, 50,000 visible files (2026-12-28): opening or closing a folder rebuilds the rows in 3.8 ms instead of 15.9,
because a file is no longer looked up as if it were a folder and a row shares its entry with the listing
(`TreeRow::entry` is an `Arc`). Asking whether the tree cache must be saved copies nothing when it need not:
2.3 -> 0.6 ms. Medians of 5 runs of 40, old and new program in turn, perf profile (`cargo test -p iron-sheets-core
--profile perf --lib rows_and_snapshot -- --ignored --nocapture`).

File tree, names that would read the same (2026-12-23): the rows that keep their hidden extension are found once per
rebuilt listing, in any sort order: 12-17 ms for 50 000 rows in one folder (dev profile), nothing on other frames.

Above `SYNC_MAX` (512) indexed files, candidate rebuilds and broad queries (`scan_len > SYNC_POOL_MAX`, 4096) run on a single persistent background worker (`wiki-complete`) fed by a latest-request mailbox that coalesces stale queries and frees replaced candidate indexes off the UI thread. Both client and worker keep a 16-entry prefix `pool_stack` so Backspace and narrowed follow-up keystrokes (`scan_len <= 4096`, when no rebuild is in flight) rank synchronously via `fuzzy_rank_scores` (skipping match-position backtracking) in 0 extra frames. When a broad query on a warm large index goes to the worker, the UI thread narrows the previous list (`keep_matching`) or falls back to O(log N) binary-searched `prefix_items` on frame 0 until the worker answers. After frame 1, when an editable Markdown note is open and the index scan is idle (`!indexer.partial()`) — or immediately when typing `[` or `#` — `WikiModel::prefetch` warms `cands`, cached `top_items` (50 items), and `#` `tags` silently on `wiki-complete` without calling `waker.wake()` (0 idle repaints). Once warm, `[[` or `Ctrl+Space` with an empty query clones `top_items` synchronously on the UI thread with `listing() == false`, and `#` tag completion reuses the prefetched `tags` without calling `Index::all_tags()`. Measured with `perf` profile (`cargo test -p iron-sheets-app-core --profile perf --lib wiki_ -- --ignored --nocapture --test-threads 1` and `cargo test -p iron-sheets --profile perf --test perf wiki_completion_cold_vs_prefetched_50k -- --nocapture --test-threads 1`):
- 5 000 candidates (`wiki_rank_time_at_5k_candidates`): first open 17.99 -> 15.29 -> **3.47 ms** (backgrounded above 512 in the app), rank per query 491.4 -> **405.6 µs**, unchanged query 637 ns; 50 000 notes `refresh_cands` 42.8 -> **35.3 ms**.
- 50 000 candidates (`wiki_query_time_at_50k_candidates`): build 142.3 -> 41.7 -> **14.2 ms**, O(1) empty query 49.9 µs, cold `"no"` 8.27 ms, pooled `"note_42"` 4.74 -> **2.70 ms**, 6-step `"pasted"` 2.45 -> **0.16 ms** total (15x faster).
- 1 000 000 synthetic files + 5 000 notes (`wiki_frame_time_at_1m_files`, `wiki_prefetch_1m_files`): cold `[[` UI-thread worst frame 60.6 µs (ready 1.79 -> **1.21 s**, then **1.17 s** with shared paths; index read lock 192.6 ms -> **40.4 ms**: the index keeps each file's relative path as an `Arc<str>` and the snapshot clones only those, A/B interleaved on a loaded machine 200.9 / 211.7 ms -> 40.5 / 40.4 ms, ready 1.25 / 1.26 s -> 1.17 / 1.17 s; build after lock 1.66 -> **1.35 s**) vs prefetched warm first `[[` **10.62 µs** synchronously in 0 extra frames (`prefetch bg` 1.82 -> **1.27 s**); `"[[P"` worst frame 42.8 µs and ready in 24.74 -> **2.16 ms (24 -> 3 frames)**, each subsequent key `"[[Pa"`..`"[[Pasted"` worst frame 8.9–13.6 µs and ready synchronously in **9.1–13.9 µs (2 -> 1 frame, 0 extra frames)**.
- Parallel candidate build (`build_cands`: the snapshot is split into up to 8 chunks that are mapped and sorted on scoped threads, merged with a 16-byte key prefix compared before the full key, then the flag/mask pass runs per chunk split at key-group borders; no `String` allocated per candidate for the `[`/`#`/`|`/`^` check), 1M files, perf profile, two runs each: build after the lock 1.27 / 1.29 s -> **0.46 / 0.44 s** (prefix compare alone 0.64 s), cold first `[[` ready 1.12 / 1.13 s -> **0.27 / 0.28 s**, `prefetch bg` -> 0.28 s; lock and UI-thread frames unchanged (39-41 ms, worst frame 56-62 µs).
- 50 000 files on disk in the app harness (`wikilink_autocomplete_stays_fast_over_50k_files`, `wiki_completion_cold_vs_prefetched_50k`): worst harness step 226 -> 1.3 ms; cold first-`[[` ready after 54.84 ms (43 frames) -> **36.66 ms (27 frames)** vs prefetched first-`[[` ready on **frame 1 (0.87 ms, 0 extra frames)** without `"Listing files..."`.

### Aliases in quick open and `[[`, heading links (2026-12-29)

Front-matter aliases are extra candidates appended behind the notes, only for notes that have them; a workspace without
aliases adds one pass over the notes per candidate rebuild (on the worker for big ones) and nothing per candidate.
Measured without aliases (perf profile, `big_palette` and `big_wiki_completion`, 17 000 notes, before / after in turn,
three runs each, another build running for most of them): median keystroke frame in quick open 0.62-0.73 -> 0.57-0.65 ms,
in `[[` completion 0.71-0.79 -> 0.74-0.83 ms: no difference. Keystroke cost with many aliases is not measured.

`heading_section` (the heading box of Live preview, run once per edit of the embedded note), medians of 41 runs in turn,
perf profile, 500 headings: plain titles 277 -> 201 µs, every title with `**bold**` 286 -> 594 µs (2 000 headings: 1.08 ->
0.79 ms and 1.14 -> 2.39 ms). A title is run through the Markdown parser only when its markup changes the GitHub slug
(links, HTML, `$math$`, `_emphasis_`, emoji) or when its slug is the one asked for.

### First command palette (Ctrl+P), 2026-12-19

A report of a slow first Ctrl+P (with a plugin) is not reproduced in-process: `cargo test -p iron-sheets --profile perf --test perf --features plugins -- palette --nocapture --test-threads 1` (`perf_first_command_palette*`), first open: Ctrl+P frame + next frame 1.74 + 0.39 ms without plugins, 1.63 + 0.27 ms with 8 plugins and 400 commands; second open 0.5-0.9 + 0.3 ms; 5 302 px of new glyphs uploaded once; the frame after Ctrl+P is requested at once. The palette model, `setting_cmds`, translations and plugin commands are cheap, nothing was changed; what the harness cannot see is.

### Make GitHub compatible (Ctrl+Alt+G)

`note.github` (palette, Ctrl+Alt+G, rebindable; Markdown notes) edits the open note in place as one transaction (`Origin::Command`, one undo step; the codebase has no export-to-copy pattern for notes, so in place was chosen). Spans come from the editor highlighter (`iron_sheets_md::github::github_edits`), so code spans and fences are never touched: `Tok::Math` formulas are converted by `iron_sheets_typst::typst_math_to_latex` (a walk over `typst_syntax::parse_math`: fractions, attachments, roots, primes, symbols by name through the codex table and `latex_for`, operators such as `sin`/`lim`, `vec`/`mat`/`cases` with `delim`, `abs`/`norm`/`floor`/`ceil`, font functions, accents, strings as `\text`) unless the math syntax setting is LaTeX or the formula already looks like LaTeX (Auto); an unconvertible formula stays and is reported (count and first formula in the status bar). Wiki links resolve through the index (`Index::resolve_file`) to a path relative to the note (`relink::rel_path`), spaces and parentheses percent-encoded, headings as GitHub anchors (`heading_anchor`); unresolved targets become `Target.md`. `==x==` becomes `<mark>x</mark>`. ` ```d2 ` blocks stay code (GitHub does not render them; `github::tests::d2_blocks_stay_code`). Runs once on the UI thread when invoked (highlight + one Typst parse per formula; not on the keystroke or frame path). Without the `typst` feature every Typst formula is reported as unconvertible. Tests: `github::tests::*` (md), `tolatex::tests::*` (typst-engine), kittest `github_compat::ctrl_alt_g_makes_the_note_github_compatible_in_one_undo_step` (screenshot `r3-github-compatible`).

### Virtual links

Module `vlinks` (off by default; [adr]). Dictionary build on the worker (perf profile, notes with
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

A 4 MB note of 42 000 list lines with 169 480 links (wiki-links with alias and heading, Markdown links), perf profile, process RSS / peak RSS (`VmHWM`) after each step: harness up 34 / 34 MB, indexed 41 / 41 MB, open in Source 58 / 58 MB, Preview shown 141 / 206 MB, Preview scrolled to the end 141 / 206 MB (`cargo test -p iron-sheets --profile perf --test perf -- link_heavy_4m_memory --nocapture --test-threads 1`, Linux only). The 1.1 GB peak of an earlier test does not show any more; the preview parse is the peak (+148 MB over Source).

### Backlink source lines (Links panel)

The backlinks thread shows the trimmed source line under each of the first 200 backlinks, read one file at a time and
only up to the needed line, after the index lock is released. 500 backlinks from 500 notes of about 55 lines, dev
profile, three runs each, time until the rows are ready: no source lines 5.6 / 5.8 / 5.5 ms, first 200 lines
5.6 / 5.5 / 5.8 ms, all 500 lines 20.8 / 20.8 / 20.9 ms (the test polls every 5 ms, so smaller differences do not show;
`cargo test -p iron-sheets-app-core source_lines_are_read -- --nocapture`).

### Quick open while the first scan runs

While the index scans, a files query also ranks the notes the file tree has listed but the index does not hold yet (hint "not indexed"). The list of those notes is built once per index candidate generation and tree rows generation (one pass over the loaded tree, a hash set of the candidates' paths), so a keystroke ranks a cached list. Release build, 50 000 indexed notes with all 500 folders loaded in the tree (50 000 tree files), first query / keystrokes "no" ... "note 123": not scanning 30.6 / 11.2, 12.3, 13.0, 6.6, 2.2, 0.4 ms, scanning 26.0 / 10.9, 12.2, 12.7, 6.9, 2.6, 0.5 ms (one run, with the whole tree already indexed, so the "not indexed" list was empty; the list is capped at 5 000 notes, so early in a first scan a keystroke ranks at most 5 000 extra rows, about 1 ms by the 50 000-row figures above; `cargo test -p iron-sheets-app-core --release quick_open_while_scanning -- --ignored --nocapture`).

### Ctrl+D (select next occurrence)

The search is one `str::find` pass from the selection, jumping past a taken selection or a non-word match instead of restarting at the next character, so overlapping occurrences are found in O(text): 5 MB note, no other occurrence, best of 5: 0.55 ms (`cargo test -p iron-sheets-app-core --release select_next_time_on_a_5mb_note -- --ignored --nocapture`).

### Section-cached Markdown parse, chunked Typst highlighting

The preview's parse worker keeps the block list per top-level section and reparses only changed sections
(`IncrementalParser`). Release, criterion, 96 KB GFM note, one character typed in
the middle, whole-note parse vs. cached refresh in the same run: without footnotes 2.30 -> 0.54 ms; with a footnote
every few sections there is no gain, such a note always takes the whole-note parse (2.46 vs. 2.50 ms, noise)
(`cargo bench -p iron-sheets-md --bench md_bench -- md/parse`; `parse_96kb_no_footnotes*`, `parse_96kb_gfm*`). Reusing
one inline builder per parse was tried and dropped: 2.31 vs. 2.46 ms and 2.40 vs. 2.30 ms in two runs, no consistent
gain. Typst keystroke highlighting edits a 2 KB chunk's own
syntax tree instead of one tree whose UTF-16 line table was recomputed to the end of the file: 100 KB 133.5 -> 8.9 µs, 1 MB 1.77 ms -> 41.7 µs per keystroke
(`cargo bench -p iron-sheets-typst --bench typst_bench -- typst/highlight`). These hold for notes without syntax
errors; while the note has a diagnostic every keystroke parses the whole note again, as before. Two dock leaves on one note keep their own
code-block scroll, copy target and drag auto-scroll (kittest `md_preview::two_leaves_on_one_note_keep_their_own_code_scroll`).

### The system's animation setting

`config.animations` is combined with the system's setting in `AppConfig::animations_on` (`follow_system_animations`, default
on); the saved value is never changed. Windows: `SPI_GETCLIENTAREAANIMATION`, the flag behind "Animation effects" (the one
Chromium maps to `prefers-reduced-motion`), read at start and when the window gets the focus again, never polled
(`os_motion.rs`). `SPI_GETHIGHCONTRAST` is read at the same moments and combined with `config.high_contrast` in
`Theme::refresh`. Linux: not read (zbus is only in the tree through AccessKit, which the minimal build leaves out).

### Frames with nothing going on

With the focus in an editor only the caret blink paints: 2 frames for each change, 1 with the caret animation off; without
focus, minimised, or with no caret nothing paints. Tests: `idle_frames::*`,
`settings::an_open_settings_window_adds_no_idle_frames`. The built program in a virtual KWin session, a folder of 330 notes open,
6 s for the frames, 3 x 10 s in turn for the CPU, other builds running beside it (2026-12-26), before -> after:

|state|frames/s|CPU %|
|-|-|-|
|one-line note, Source|18.0 -> 4.0|1.8-2.9 -> 0.6-0.7|
|same, caret animation or all animations off|18 -> 2.0| |
|one-line note, Live or Split|18 -> 4.0| |
|100 KB note, Split|17.8 -> 4.0|2.9-3.2 -> 0.6-0.7|
|calendar, outline or search in the sidebar|18.0 -> 4.0|2.3-2.5 -> 0.5 (calendar)|
|Markdown preview only, terminal, no focus, minimised|0 -> 0|0 -> 0 (no focus)|

Blocks of the Markdown preview on whole pixels, 100 KB note, medians of three runs in turn (`general::perf_typing_100k_*`,
machine busy): keystroke frame Preview 0.61 / 0.66 / 0.74 -> 0.59 / 0.65 / 0.98 ms, Split 1.19 / 1.29 / 1.42 -> 1.01 /
1.12 / 1.76 ms: within noise.

### Tabs and split leaves

One layout model and one widget draw the main area, both sidebars and every window ([adr], limits:
[issue], how to use it: [guide.md](guide.md)). Tests: `layout::tests` and `dock::*` (unit),
`dock*`, `tabs_dock`, `sidepane_dock`, `panel_windows` (kittests). Against the
earlier egui_dock version (perf profile, three interleaved runs, medians, before -> after): idle frame with 3 panes and
60 tabs (`dock_perf::dock_idle_frame_three_leaves_sixty_tabs`) 0.43 / 0.43 / 0.43 -> 0.33 / 0.33 / 0.33 ms; 100 KB note
(`general::perf_typing_100k_source_only`, `_split_view`): keystroke Source 0.75 / 0.63 / 0.71 -> 0.63 / 0.62 / 0.71 ms,
Split 0.72 / 0.83 / 0.89 -> 0.88 / 0.78 / 0.82 ms, idle Source 0.21 / 0.21 / 0.23 -> 0.19 / 0.20 / 0.21 ms, Split 0.24 /
0.24 / 0.25 -> 0.23 / 0.23 / 0.23 ms: typing is within noise. Tab title galleys are cached per egui context and dropped when egui resets its font atlas (before, a
thread-local cache could hand out galleys pointing into another context's or a reset atlas: garbled tab titles; test
`elide::tests::title_galleys_are_never_shared_between_contexts`); the same idle frame, three runs, before -> after:
0.32 / 0.33 / 0.34 -> 0.39 / 0.34 / 0.34 ms (the first run after a build is noisy).

Sideways scroll per tab (`PaneScroll::x` / `force_x` / `blocks_x`, `PdfView::x`, session `TabState::scroll_x`,
`preview_x`, `blocks_x`): the editor without wrapping, the PDF viewer and the Typst preview (zoomed), and wide tables and
code blocks in the Markdown preview keep their sideways position when switching tabs and after a restart. Kittests
`tabs_dock::a_zoomed_pdf_keeps_its_sideways_scroll_across_tab_switches_and_a_restart`,
`tabs_dock::unwrapped_editor_and_wide_preview_table_keep_their_sideways_scroll_after_a_restart`.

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
1.33 / 1.44 / 1.59 ms, two leaves on two boards 2.40 / 2.40 / 2.39 -> 2.22 / 2.33 / 2.45 ms: within the run-to-run noise.

System fonts for monochrome symbols (colour fonts refused by their tables instead of skipping the emoji blocks by code point; `sysfont::tests::first_use_cost`, test profile, provider ready): a colour emoji no bundled font has 0.1-0.2 ms (tofu), `✔` `→` `♞` 0.0 ms with a glyph. Without the worker's emoji warm-up the first colour emoji took 132-478 ms in layout. Colour emoji from the system font (2026-12-16, `first_use_cost`, `--release`, Noto Color Emoji, provider ready, first layout of each emoji, before -> after): `😀` 0.3 -> 0.2 ms, `🚀` 0.1 (tofu) -> 0.2 ms, `🛸` 0.4 -> 0.1 ms, `🥑` 0.1 (tofu) -> 0.1 ms, `🫠` 0.1 (tofu) -> 0.1 ms; `😀` and `🛸` had a monochrome glyph from another system font before. Colours in every view: `md_preview::emoji_are_drawn_in_colour_in_tree_tab_editor_and_preview`. The arrow keys step over a whole grapheme cluster (`motion::step`, `unicode_segmentation::GraphemeCursor`, O(cluster)); Backspace still removes one code point.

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

Every sidebar view (Files, Search, Outline, Links, Symbols, Git, Calendar, Plugins, Tags) is a tab like a note and moves the
same way (see "Tabs and split leaves"). A sidebar with one view has no tab bar and the strip switches
it in place, as before. Ctrl+B hides only the sidebar; view shortcuts find a view wherever it is docked. The sidebar
layout is saved with the session (`DockLayout::sidebar`; old sessions get one sidebar view). Cost with the earlier two-dock version, perf profile,
HEAD vs this change, two interleaved runs, medians: 100 KB Source keystroke 0.88 0.84 / 0.77 0.46 ms, idle 0.27 0.19
/ 0.23 0.19 ms; 100 KB Split keystroke 1.06 0.56 / 1.03 0.54 ms, idle 0.26 0.22 / 0.33 0.22 ms
(`general::perf_typing_100k_source_only`, `general::perf_typing_100k_split_view`): within noise; the default sidebar
draws its one view directly, without a dock area.

The outline of a Markdown note reads headings only (`links::scan_markdown_headings`, the line loop of the index scan without links and tags) on the UI thread, at most every 150 ms. One `OutlineModel::update` on a generated note dense in links, perf profile, 2027-01-01, median of 21, before -> after: 1 MB 4.1 -> 1.8 ms, 5 MB 20.3 -> 8.7 ms; finding the line starts with `memchr` is part of that (that step alone, 5 MB: 3.9 -> 2.1 ms).

### Live preview

Cost, 100 KB note, test profile, medians of two runs, Source -> Live: keystroke frame 0.61 / 0.66 -> 0.69 / 0.64 ms, caret down a line 0.41 / 0.47 -> 0.43 / 0.46 ms (p90 0.47 / 0.66 -> 0.72 / 0.61 ms), idle frame 0.35 / 0.34 -> 0.35 / 0.35 ms (`cargo test -p iron-sheets --test perf -- general::perf_typing_100k_source_only general::perf_typing_100k_live --nocapture --test-threads 1`). Blocks (release build, two runs, before -> after): 100 KB note of 700 sections each with a formula, a fence and a task (10 000 lines): keystroke frame 0.28 / 0.28 -> 0.66 / 0.43 ms (the blocks are found anew per edit, about 90 µs for these 10 000 lines), caret down through the blocks 0.23 / 0.23 -> 0.27 / 0.26 ms, idle frame 0.13 / 0.13 -> 0.14 / 0.14 ms; the usual 100 KB note in Live 0.33 / 0.33 -> 0.39 / 0.36 ms per keystroke; Source 0.32 / 0.32 -> 0.37 / 0.33 ms and Split 0.38 / 0.38 -> 0.41 / 0.43 ms per keystroke (run-to-run noise of this size), idle frames unchanged (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_blocks_live general::perf_typing_100k_live general::perf_typing_100k_source_only general::perf_typing_100k_split_view --nocapture --test-threads 1`). Tables, task clicks and callouts (release build, the two test binaries run in turn three times on the same machine, medians of the three runs' medians, before -> after): 100 KB note of 569 sections each with a 4-row table (typing lands in a table, which then shows its source): keystroke frame 0.44 -> 0.54 ms (p90 0.52 -> 0.65 ms; `live::blocks` finds the tables per edit, 59 -> 92 µs for these 9 700 lines, and hashes each table's text as the key of its grid), caret down through the tables 0.32 -> 0.35 ms (p90 0.42 -> 0.53 ms; each table it leaves gets its grid back), idle frame 0.14 -> 0.16 ms (grid lines and cell galleys instead of text rows), no repaints while idle; the usual 100 KB note 0.45 -> 0.47 ms per keystroke, idle 0.16 -> 0.16 ms; the blocks note 0.52 -> 0.53 ms, idle 0.14 -> 0.14 ms (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_tables_live general::perf_typing_100k_live general::perf_typing_100k_blocks_live --nocapture --test-threads 1`). Editing in cells (release build, one run each, before = the table turned to source on entry -> after = the grid stays, a grid made anew per keystroke for the edited table): caret in a cell of a table in the middle of that tables note: keystroke frame 0.75 -> 0.77 ms (p90 1.06 -> 0.90 ms), Tab between cells 0.75 -> 0.38 ms (p90 0.93 -> 0.93 ms; before, Tab typed spaces), caret down 0.50 -> 0.36 ms, idle frame 0.16 -> 0.16 ms, no repaints while idle; the tables note with the caret at its middle 0.78 -> 0.85 ms (p90 0.93 -> 0.94 ms) (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_in_a_table_cell_live general::perf_typing_100k_tables_live --nocapture --test-threads 1`).

Inline math and front matter in Live (Live v3 G4/G5, merged 2026-12-01). Perf profile, keystroke frame medians of three interleaved runs, before -> after: the usual 100 KB note 0.96 / 0.82 / 0.64 -> 1.03 / 0.83 / 0.89 ms, the 100 KB math note (2 700 inline formulas) 0.80 / 0.73 / 0.53 -> 0.92 / 0.83 / 0.63 ms; caret down and idle frames unchanged within noise (idle 0.14-0.20 ms both) (`general::perf_typing_100k_live`, `general::perf_typing_100k_math_live`, binaries run directly). About +0.1 ms per keystroke: finding and hashing the formulas per edit.

Live keystroke path (blocks per edit, tables, 2026-12-02). Blocks are found again only around an edit (md `live::Scanner`): release, median of 200 edits, a note dense with blocks (a formula, a fence, a table and a task per section): 100 KB (12 800 lines) 323 µs -> 7.8 µs, 1 MB (126 000 lines) 2.80 ms -> 51 µs (the rest is walking the highlighter's line list to the restart point) (`cargo test -p iron-sheets-md --release --lib bench_blocks_per_edit -- --ignored --nocapture`). Tables: a look is built from the previous one, rows are styled and measured only near the view, a changed column width re-wraps the near cells from their galleys. Perf profile, keystroke frame medians, before (three runs) -> after (three runs), binaries run in turn on a shared machine: typing in a cell of a 200-row table (`perf_typing_in_a_200_row_table_live`, new) 6.34 / 6.48 / 6.70 -> 1.12 / 1.36 / 1.55 ms (p90 6.71-7.31 -> 1.34-2.30 ms), Tab between its cells 0.86-0.98 -> 0.58-0.82 ms, caret into / out of it 0.62 / 0.62 / 0.64 -> 0.68 / 0.68 / 0.75 ms median but max 3.9-4.6 -> 1.4-1.5 ms (the first entry built the whole grid), idle 0.26-0.27 -> 0.27 ms; the 100 KB tables note typing 1.22-1.42 -> 1.07-1.13 ms, in a cell 1.16-1.30 -> 0.97-1.06 ms; the usual 100 KB note 0.50-0.95 -> 0.54-0.84 ms, the 100 KB blocks note 0.61-0.97 -> 0.50-0.82 ms, the 1 MB note (`perf_typing_1m_live`, new) 0.46-0.85 -> 0.59-0.91 ms, the 100 KB math note 0.76-0.95 -> 0.35-0.73 ms: for the notes without big tables the saving (0.3 ms at 100 KB, 2.7 ms at 1 MB of dense blocks; these notes have fewer blocks per line) is inside the run-to-run noise. Idle frames unchanged (0.16-0.30 ms both). (`cargo test -p iron-sheets --profile perf --test perf -- general::perf_typing_100k_live general::perf_typing_100k_blocks_live general::perf_typing_1m_live general::perf_typing_in_a_200_row_table_live general::perf_typing_100k_tables_live general::perf_typing_100k_in_a_table_cell_live general::perf_typing_100k_math_live --nocapture --test-threads 1`.)

Also in Live: a formula in a heading renders at the heading's size; `<kbd>` gets a keycap border; a long line cut into chunks shows its whole source when the caret is on it; dragging a table row or column grip near the pane's top or bottom edge scrolls the pane (drop anywhere in a long table); "Insert table" in the command palette inserts a 3-column table (header and one row) on its own lines with the caret in the first cell.

Live tables and paste (2026-12-08). Double and triple clicks are clamped to the cell under the pointer (setting "Double-click on a table opens its source", off); a selection in a cell no longer paints a sliver at the table's left edge (selections are not painted on concealed units); a table is fitted to the pane minus its two buttons (`2 * interact_size.y + 8`), and the buttons are clamped into the pane when the minimum column widths still overflow; Shift+Up / Down in a cell lands in the cell above / below, so the block of cells can be cleared (it used to land in the concealed row and Delete joined the rows). A table or embed box on the last line: Down or a click below adds one `\n` (an edit, undoable). Paste: `iron_sheets_md::html_to_markdown` is a small pure-Rust HTML reader (no new crate: the existing tag parser and entity table of `md::html`), the clipboard's HTML comes from arboard (`os_clip::html`, already a dependency) only when a paste arrives, read on the `iron-sheets-clipboard` thread (`os_clip::read_async`); the editor drops egui's Paste event, waits without blocking the frame (kittest `a_slow_clipboard_owner_does_not_stall_the_frame_and_the_paste_lands_later`: a 400 ms owner, the frame returns in under 200 ms) and re-injects the converted Markdown (or the plain text after 2 s); a table wider than the pane at minimum column widths scrolls sideways (`TableLook::scroll_by`, kittest `a_table_too_wide_for_the_pane_scrolls_sideways_and_follows_the_caret`); `md::table::tsv_of_gfm`, `md::paste_on_line`. Tests: `tables_batch::*` (kittest), md `from_html` unit tests, `table::a_pasted_gfm_table_turns_into_tab_separated_cells`, `edit::block_markdown_pasted_after_text_starts_its_own_line`. Nothing new runs on the keystroke or idle frame path except a focus check and an event scan for Paste per editor frame.

Task boxes (2026-12-11). `☐`/`☑` come from a bundled symbol fallback font (`SymbolFallback-Subset.ttf`, 125 KB / 594 code points since 2026-12-17: U+2610-2612, the chess pieces and every character of Typst's `sym` module that egui's fonts lack, such as `note.*`, `rest.*`, control pictures, currency signs and the math letters and operators also in New Computer Modern Math (that font is not in the plain Proportional/Monospace families and is missing without the `typst` feature); subsets of Noto fonts built by `scripts/symbol-fallback-font.py`; every build, last fallback of all families), so Live mode, the symbol panel and completions never wait for system fonts or show tofu (still missing). The editor highlighter gives a box, bullet or quote mark only to containers CommonMark can read as such: one indented 4 columns past the last list item's content (or past a `>`) is indented code or a continuation (limits). `hl_window_bench`, release, before -> after: full highlight 1 / 5 / 10 MB 5.3 / 19.0 / 39.2 -> 5.2 / 22.0 / 38.4 ms, `IncrementalHighlighter` keystroke update median 0.066 / 0.332 / 1.133 -> 0.068 / 0.325 / 1.164 ms, `WindowHighlighter::tokens` for one paragraph 0.2 -> 0.2 us (noise). `WindowHighlighter` on outlines, release: 9 000 lines `  - item` (385 KB) `tokens` near the end 1.0 us, mid-document keystroke dirties 133 bytes; 9 000 continuation or indented-code lines (no restart line, 256-line look-back cap) 40-44 us per `tokens` call, 11 KB dirty per keystroke. Nested lists (2026-12-19): the list context is a stack of content columns (`ListCtx`), so every sibling of an indented sub-list keeps its bullet (`* a` / `    * b` / `    * c`), also in quotes and callouts. Only column-0 lines that do not start with `>` restart the context now: `cargo bench -p iron-sheets-md --bench md_bench -- md/highlight`, before -> after: full 96 KB 237 -> 248 us, incremental keystroke 4.52 -> 4.61 us, window keystroke 5.24 -> 5.94 us, window paragraph tokens 0.60 -> 0.55 us (noise); after the review fix (a quote inside an item keeps the item, `>` in indented code is not counted): 243 us, 4.40 us, 5.81 us, 0.69 us (wide spread, 0.64-0.73); 9 000 lines `  - item` under one `- top`: `tokens` near the end 1.0 -> 37.5 us (256-line look-back), mid-document keystroke dirties 6.5 KB.

Preview list markers scale with the text (2026-12-16): bullets, task boxes, list numbers, the quote and callout bars and the list indents are sized from the preview font size (`layout::em`, 15 px = 1), so zoom (Ctrl+= changes the font size) and the preview font size setting keep their proportions; a marker before a heading (`- ## Title`) takes the heading's size (`layout::first_size`); a list number too wide for the indent at that size (`10. # Ten`) shrinks to fit, so it never spills left of the list column (`md_preview::list_numbers_before_a_heading_stay_inside_the_list_column`). `md_preview::list_markers_scale_with_the_text_size` compares the marker size to the line height at 15 and 30 px (before: bullet 0.35 / 0.18 of the line, task box 0.82 / 0.41, quote bar 0.18 / 0.09; after: equal within 30 %). A few multiplications per painted container: no measurable frame cost. Left fixed on purpose: the code block, table and kbd paddings and the 1 px rules (hairlines stay hairlines).

### Sticky table header

2026-12-17. A table taller than the preview repaints its header row at the top of the pane (two extra galleys and three lines per frame, only while the table crosses the top edge). `find_preview::a_long_table_keeps_its_header_on_screen_while_scrolled` (2000-row table scrolled into its middle, whole app frame, test profile, two runs): 1.80 / 2.10 ms before, 1.98 / 2.21 ms after, within run-to-run noise. The table itself still lays out and paints every row of the block. The header sticks only when it is shorter than a third of the pane; the stuck bar takes clicks and drags (its links stay clickable), so they never reach the row hidden under it, and it shows find marks of the header cells. Find scrolls a current match that the bar covers, and its follow-up scroll ends after 10 frames or at the first wheel scroll.

### Themes and snippets

Themes v2 (every colour token themeable, two-variant files, snippets, hot reload; [themes.md](themes.md)). Rebuild of the theme after a settings change (`Theme::refresh` with a new `settings_gen`, Sepia chosen: effective config, three `ThemeModel`s, egui styles), dev profile (deps optimised, own code opt-level 1), mean of 40, old and new test binaries run in turn three times: 0.009 / 0.009 / 0.012 -> 0.034 / 0.032 / 0.033 ms (group keys are expanded and every layer stacked per variant, a few small map allocations); it runs only when a setting or a theme file changes, never in an idle frame or on a keystroke. Startup without a theme or snippet (harness creation and first frame, best of 5): 8.8 / 8.8 / 8.3 -> 8.4 / 8.4 / 8.2 ms, unchanged within noise; no file or folder is read for themes then, and no watcher is started (`cargo test -p iron-sheets --test it themes::theme_rebuild_and_startup_timing -- --nocapture`).

Theme and dark mode are two settings (Settings > Appearance > Theme and > Dark mode; config `theme_file` and `theme`): a theme never switches the mode, and a one-variant theme file gets its other variant derived at parse time (`core::themes::flip_lightness`, HSL lightness mirrored with a 1.2 gamma push; the built-ins pass the contrast test in both variants, `theme_model::tests::builtin_themes_meet_contrast`). The derivation runs once per theme load on the loader thread, never per frame. Old configs that chose a one-variant theme migrate to that theme's mode (`themes_rev`). Screenshots: `themes::every_theme_has_a_light_and_a_dark_variant` (`theme_{default,sepia,fjord}_{light,dark}.png`).

### Editable embeds

Cost (release, 100 KB note, before -> after): keystroke frame Live 0.40 -> 0.40 / 0.38 ms (p90 0.50 -> 0.49 / 0.43), Source 0.35 -> 0.43 / 0.38 ms (p90 0.48 -> 0.61 / 0.55: Source now finds the embed lines per edit, as Live does), caret down and idle frames unchanged (0.21 -> 0.23 ms, 0.15 -> 0.16 ms); 100 KB note with 20 embeds, 5 on the first screen, Live: open 0.36 ms (2 frames, notes read in the background), typing in a box 0.32 ms (p90 0.41), caret out of / into a box 0.20 / 0.20 ms (p90 0.24 / 0.26), idle frame 0.19 ms, no repaints while idle (`cargo test --profile perf -p iron-sheets --test perf -- general::perf_typing_100k_live general::perf_typing_100k_source_only general::perf_typing_in_an_embed_100k_live --nocapture --test-threads 1`).

### Folding embeds and embed sizes

Every embed has a fold triangle at the left of its title row: note embeds, `.typ` source embeds and PDF / Typst page embeds, in the preview and in the Source and Live boxes. Folded, the embed is its title row only (nothing is laid out, loaded or rendered for its body); the triangle unfolds it. Setting "Embeds: Collapsed" makes every embed start folded in both panes (before, only the preview folded). The state lasts for the session: the editor keeps it per tab and embed, the preview per note and embed block; the two panes fold separately. Folding changes only the embed's own height, so content above it stays where it is (editor: the height goes through the box's look like any other height change; preview: `rebuild_heights` re-measures only the toggled block), and the scroll-sync maps see a short block. A fold inside an embed re-lays out the note's embed blocks once. A fold is kept as open or folded, not as "the other way than the setting", so changing "Embeds" leaves the embeds the user has touched alone. Callouts inside an embed fold as in the note itself.

Page embeds (`![[x.pdf]]`, `![[Doc.typ#page=2]]`) have a title row in the preview too, like the editor boxes: "» Doc.typ › Page 2 of 3" (the page count when the file is loaded; an out-of-range `#page=` shows the clamped page in both panes). A plain click on it does nothing; Ctrl+click opens the file at that page, Ctrl+Shift+click or a middle click in a new tab (`ctrl_open`, as on the page itself).

Settings > Preview > Embeds & hover:
- "Maximum embed height (rows)" (default 40, 4-400): the editor boxes' cap (it was a constant of 40 rows), and now also the preview's: a note embed there stops after that many rows of body text (`rows × 1.25 × body size`) and ends with "Show more in the note". Before, the preview stopped at a fixed 420 px; at the default it now goes to about 750 px, close to the editor box, so split view lines up better.
- "Page embed width (% of pane)" (default 100, 10-100, with `pdf-view`): the widest a page embed may be. Pages still show at their natural size when that is smaller.
- "Default page embed height (px, 0 = natural)" (default 0, with `pdf-view`): the height of a page embed without its own size. A `#height=` fragment, and in the preview and the editor boxes a `|WxH` / `|W` size, wins. While the page loads its placeholder has that height (the placeholder clamp went from 480 to 4000 px).

The two page settings apply to `![[…]]` page embeds and, since 2026-12-22, to `![](x.pdf)` alone on a line, which is the same embed. Old configs load with the defaults (`embed_size_options_default_and_roundtrip`). The settings are part of the preview's embed cache key, so changing one re-lays out the embeds only.

Cost, perf profile, `preview_perf::preview_media_note_ui_thread` (a note with 20 images and 5 note embeds, 600 frames), three interleaved runs before -> after: UI thread total 162.6 / 126.4 / 128.2 -> 125.3 / 127.6 / 128.4 ms (about 0.21 ms a frame both; max frame 1.7-2.1 -> 1.5-1.9 ms): unchanged within noise. The per-frame additions are one egui memory read and one hit area per editor box on screen, and a few XORs in the preview's embed key. `general::perf_typing_in_an_embed_100k_live` panics before and after this change where the test's fonts have no glyph for U+2610, so the Live keystroke / idle numbers with embeds were not re-measured. Tests: `embeds::every_embed_folds_to_its_title_row_and_back_in_each_view`, `embeds::collapsed_mode_starts_every_pane_folded`, `embeds::size_settings_change_the_embed_boxes`, `embeds::a_preview_page_embed_has_a_title_row_that_opens_on_ctrl_click`.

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

Idle prefetch after a relayout (2026-12-12): a frame that skips the idle prefetch (input, a relayout such as a late code-highlight result demoting code units, or a forced scroll) asks for another frame while units around the view are still estimated; before, it relied on the background wake and could leave them estimated until the next input (`bignote_screens::idle_frames_lay_out_the_paragraphs_around_the_viewport_and_then_stop`, with a no-op waker: 20/20 failures -> 0/20). Cost, perf profile, two interleaved runs, before -> after: 1 MB note typing at the end, key frame median 0.39 / 0.53 -> 0.41 / 0.54 ms, next frame 0.27 / 0.27 -> 0.27 / 0.26 ms; 5 MB 0.82 / 0.91 -> 1.10 / 0.89 ms, next frame 0.27 / 0.31 -> 0.34 / 0.29 ms (run-to-run noise; keystroke frames took the same path before) (`editor_perf::editor_1mb_typing_end editor_perf::editor_5mb_typing_end`). The debug overlay lists in-flight code highlights.

Status bar selection count: cached by selection ranges and document version, so an unchanged frame only compares the ranges. Select All reuses the whole-note counts. Any other selection is counted in steps of 256 KiB per frame (0.4 to 0.6 ms per step, release, best of 50 runs over 256 KiB of prose, single letters and Japanese).

Block links (`#^id`) are looked up in the target note's text on the click, not in the index: the lines ending in `^id` outside code fences, then a parse of just that block with the lookup embeds use (8 ms for a 5 MB note, release; parsing the whole note took 540 ms).

Before S8, the A/B against the removed `TextEdit` editor (median): keystroke 10 KB 0.62 -> 0.35 ms, 100 KB 0.60 -> 0.35 ms, 1 MB 2.84 -> 0.52 ms, 5 MB 16.6 -> 1.1 ms, 20 MB 54 -> 4.3 ms; scroll step 1 MB 3.2 -> 0.48 ms, 20 MB 69 -> 4.1 ms; process RSS after opening 20 MB 285 -> 165 MB; idle frames asking for an immediate repaint in 3 s 180 -> 0 of 180. Start-up to the first frame is unchanged (3.4 ms, nothing of the editor runs before it). Reproduce: `cargo test --profile perf -p iron-sheets --test perf -- bignote_perf:: --nocapture --test-threads 1` (`--ignored` adds 20 MB, `keystroke_big` and `own_with_accesskit`).

Removing the second editor (S8): 2939 lines deleted and 562 added in 25 code and test files (`crates/ui-egui/src`: 1957 deleted, 251 added: the `TextEdit` path, its undo cap and char/byte conversions, the whole-note galley mode of the layout cache with its patching, the per-tab engine latch, the legacy-only editing keys in `features.rs`, the galley find painter and gutter row table; the tests that compared both editors); a clean dev build of `iron-sheets-ui-egui` took 8.9 s before and 8.7 s after (median of 3, `cargo build -p iron-sheets-ui-egui --features wayland` after `cargo clean -p iron-sheets-ui-egui`, dependencies built).

Multiple carets (S9, release, `--test perf`, median, one run each): keystroke with one caret at 100 KB 0.43 -> 0.43 / 0.41 ms and at 1 MB 0.47 -> 0.45 ms (before -> after S9, two after runs at 100 KB); with 20 carets on screen 0.67 ms and with 200 carets spread through a 100 KB note 1.40 ms per keystroke (one transaction and one relayout of the changed lines per key, `bignote_perf::keystroke_carets_100k`).

Editor view fixes (U17): the selection-highlighted copy of a unit galley is kept between frames (keyed by the unit galley, the selected byte ranges and the colours) instead of being made every frame; squiggles are a wave painted after the text; an IME preedit is laid out in the caret's unit with its syntax colours. 1 MB note, Source, perf profile, binaries run in turn (before / after, three pairs, medians): idle frame with a 6 KB selection on screen 0.17 / 0.16 / 0.17 -> 0.16 / 0.15 / 0.15 ms, idle frame without one 0.15 -> 0.15 ms, keystroke frame 0.39 / 0.45 / 0.37 -> 0.42 / 0.40 / 0.39 ms, the frame after it 0.27 / 0.23 / 0.24 -> 0.25 / 0.27 / 0.24 ms (keystroke changes within noise). `cargo test -p iron-sheets --profile perf --test perf -- editor_perf::editor_1mb_idle_with_selection editor_perf::editor_1mb_source --nocapture --test-threads 1`.

Find in note off the UI thread (U13): the find bar no longer rescans the note on the UI thread; a worker scans per (version, query, options) and the bar shows the previous matches until it answers. 1 MB note, Source, find bar open on `ipsum` (3 379 matches), 30 keystrokes, perf profile, medians of three runs each, before -> after: the frame after a keystroke (where the rescan ran) 1.22 / 1.34 / 1.22 -> 0.62 / 0.61 / 0.58 ms, the keystroke frame 1.23 / 1.21 / 1.25 -> 1.13 / 1.14 / 1.11 ms (the same note with the bar closed: 0.89 and 0.37 ms; what remains is the copy of the text for the job and the match painting). `cargo test -p iron-sheets --profile perf --test perf -- editor_perf::editor_1mb_typing_with_find_open --nocapture --test-threads 1`.

Highlighter on hostile lines: an emphasis closer search shares the line's memo of backtick runs without a closer (by length, valid from the run that found none) with the code span rule, and treats runs of 64 or more backticks as literal, as the code span rule does. One 80 KB line of nine unclosed emphasis openers followed by backtick runs of 1 to 399 backticks: 185 ms -> 7.3 ms; 20 KB of alternating backticks and `*`: 0.5 -> 0.5 ms (unchanged; dev profile, one run each, `cargo test -p iron-sheets-md --test it unmatched_backtick -- --nocapture`).

Notes full of openers that never close (perf profile, 2027-01-01, 15,000 to 120,000 repeats, one run, before -> after): parse `<a ` 4,740 -> 1.7 ms, `\$x ` 689 -> 5.8 ms, `$$` with `5$` lines 559 -> 9.8 ms, `&` in an attribute 354 -> 1.1 ms; highlight `>` 877 -> 0.3 ms, `+ ` 150 -> 0.1 ms, `http://)))` 304 -> 0.2 ms; link scan `[[a ` 4,478 -> 17.5 ms, `[a](b ` 549 -> 0.5 ms, 15,000 different tags 157 -> 2.6 ms. An ordinary note of 8,000 paragraphs scans as before (5.3-5.4 -> 5.4-5.5 ms). Brackets are matched directly within 512 bytes and from one table per line beyond that; a link target ends after 4,096 bytes.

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

Split view keeps tall blocks and embeds aligned: the preview maps each block over its own source lines only (no share of the blank lines around tall blocks any more, ADR ui-preview-markdown-pipeline). With the editor's box top at the viewport top, the preview's box top was off by 138.6 px for a 673 px Typst page embed and 41.6 px for a 202 px note embed (measured from the embed line's top), now 13.8 / 13.0 px (the editor's text row above its box); a Mermaid fence and a `$$` block were and stay 0 px, at the box top and at mid-box (`scroll_align::split_view_keeps_tall_blocks_and_embeds_aligned`). Cost: the map loop does less work; `preview_perf::preview_1mb_split`, 4 interleaved runs before -> after, perf profile: steady frame median 0.21 -> 0.21 ms, wheel median 0.40-0.41 -> 0.40-0.41 ms, keystroke (edit frame) median 0.85-0.95 -> 0.91-1.08 ms, after-edit frames median 2.04-2.14 -> 1.90-2.13 ms: within noise. Trade-off: a tall block over one source line now moves the preview by its height per editor row (tall-block trace in `render::scroll_sync_smoothness_report`: follower/driver step ratio 18.75, the limit went from 12 to 25).

Editor layout of a fresh 5 MB note (164 000 units), perf profile, `editor::paragraphs::tests::open_5mb_breakdown` (ignored test; run with `--ignored --nocapture`): about 9 ms in all, of which the line split 1.6 ms, the placeholder per unit 4.2 ms, the copy of the text into the layout job 1.1 ms, the unit tops 1.5 ms. A direct-indexed placeholder cache for short units (instead of the hash map, with the unit's `Info`) measured no gain and was dropped; building placeholders lazily would restructure `LineCache` for a few ms on a 5 MB note (the Doherty threshold is 400 ms), so it is not done.

### Resizing the window, 2026-12-23

CPU time of one frame (UI pass and tessellation, no GPU, no window system) while the window width changes by 7 pt every frame,
`resize_perf::resizing_the_window`, release speed, Linux, before -> after (after: two runs). Medians in ms:

| Open | before | after |
|-|-|-|
| 5 MB Markdown, Preview | 8.53 | 1.07 / 1.58 |
| 5 MB Markdown, Split | 12.21 | 4.27 / 3.84 |
| 5 MB Markdown, Source | 2.89 | 3.64 / 3.07 (not changed) |
| 100 KB Markdown, Source / Live / Preview / Split | 1.34 / 1.72 / 0.60 / 2.22 | 1.30 / 1.66 / 0.59 / 1.78 |
| 12 Mermaid diagrams, Preview | 0.31 | 0.21 / 0.32 |
| Typst, 30 pages, Preview / Split | 0.27 / 1.31 | 0.32 / 1.02 |
| three panes, 100 KB, Split | 1.53 | 2.00 / 1.22 |

While the width keeps changing the Markdown preview lays out only the blocks on screen and keeps the old heights of all others;
200 ms after the last change it does the full pass once (the maximum of a 5 MB note stays at 10-18 ms, one frame). The Typst
preview scales the page pictures it has and draws the pages again once, after the same rest, instead of at every 1/8 step of
the scale; a PDF fitted to the pane does the same after 120 ms, instead of at every 5% step. Small notes were already cheap, so on Windows most of the time is expected outside these numbers. Since each tab keeps its own preview layout (one note
in two panes of different width), two more runs: 5 MB Preview 1.22 / 1.26 ms, Split 4.00 / 4.08 ms. Not timed: a PDF tab and a large file tree.
Tests: `fullscreen::a_preview_dragged_to_a_width_ends_up_as_one_opened_at_that_width`,
`preview::typst::imp::tests::pages_are_drawn_again_once_the_width_rests`, `pdf::a_pdf_is_drawn_again_once_after_the_window_was_dragged`.

### Preview caret and long literal code

"Show cursor in preview" takes the caret's line and the block's source range from the doc's line index instead of
counting newlines in the text. Idle preview frame of a 1 MB note in Preview mode with the caret near its end (perf
profile, `preview_perf::preview_caret_1mb`, two runs, medians of 60 frames, caret off / on): before 0.27 / 1.33 and
0.18 / 1.38 ms, after 0.18 / 0.18 and 0.18 / 0.18 ms.

The caret's place comes from the parser: `iron_sheets_md::shown_sources` parses the block's source once more and maps every
shown character to its source range (kept for the last 16 blocks, so an idle frame does not parse; with other people's
carets and marks in 2 / 8 blocks of 600 characters, dev profile: 65 / 252 us per frame with one kept block, now 0.3 / 1.7). Same test, before -> after
(2026-12-23, medians, caret off / on): 0.22 / 0.22 -> 0.21 / 0.22 ms. Typing and idle frames of a 100 KB note with this,
underlined headings and saved folds, five alternating runs, medians before -> after: Source 0.61 -> 0.62 ms, Live
0.66 -> 0.68 ms, Preview 0.40 -> 0.39 ms, idle 0.17-0.19 ms in all three, unchanged (`general::perf_typing_100k_*`).

Literal code (the editor font ligates, "Ligatures in code" off) above 8 KB used plain Monospace; it now stays in the
editor font, laid out unsplit, and `paint_code` paints the lines in the clip rect as split per-line galleys. Layout of
the block when the note opens, ASCII art with `->`/`=>`/`<==` (`preview_perf::preview_long_literal_code`, median of 5
opens, two runs): 15 KB 0.09 / 0.10 -> 0.17 / 0.18 ms, 104 KB 0.45 / 0.44 -> 0.56 / 0.57 ms (the editor font shapes
more slowly than DejaVu Sans Mono; splitting the whole block was about 30 ms at 104 KB); steady frame with the block on
screen (the per-line galleys come from egui's galley cache) 0.14-0.16 -> 0.19 ms median.

### Very long tables and code blocks in the preview

A table or a code block too long to lay out in one frame is laid out over several (`LAYOUT_BUDGET`, 6 ms of new layout
a frame, `preview/md/layout.rs`). A code block keeps its full height and lays out the lines in view first; the others
are blank until their turn. A table's column widths need every cell, so until the last one it is an empty grid with rows
one line high (its final height when no cell wraps; the columns can widen when the text appears). Copy takes such a
table from the source; find marks its cells once it is there. Cells and lines kept from before need no wait, so typing
changes nothing on screen. Embeds are still laid out at once. A table whose changed cells alone need more than the
budget (mostly formulas or pictures, which are not kept) shows the empty grid for those frames.

`feel_perf::a_long_table_opened_scrolled_and_typed_in` / `a_long_code_block_opened_scrolled_and_typed_in` (Windows,
12 threads, perf profile, Rust 1.101, 2026-12-29, old and new in turn, median of 3 runs), Preview mode, longest frame
while the note opens: table of 1000 rows 40.4 -> 7.6 ms, 5000 rows 207 -> 9.1 ms (Split 209 -> 12.7); code of 5000
lines 18.2 -> 8.8 ms, 50 000 lines 155 -> 11.1 ms (Split 153 -> 11.2). The price: the 5000-row table shows its text
after about 40 frames of about 7 ms instead of one long frame, and the 50 000-line block goes on filling for a few
seconds after opening, at about 9 ms a frame (0.2 ms once done); its longest frame between keys fell from 27 to 17 ms.
Steady, wheel and key frames after loading are unchanged.

### Typst preview while typing

The preview shows every finished PDF, also when a newer layout is already there (it used to be thrown away: with edits faster than
the export 0 new previews in 59 edits, now 8). It is written without accessibility tags, which only saved PDFs carry: 100 pages with
tables 19-21 ms and 585 KB -> 11-13 ms and 121 KB (`cargo test -p iron-sheets-typst --profile perf --test it -- preview_pdf_of --ignored
--nocapture`, 2027-01-01). Page pictures of PDF and Typst documents out of view share one limit of 192 MB (each keeps at least two
pages); before, every open document kept its own.

### Find in large tables

With find open the preview draws only the cells in view and keeps the matches of all cells (it drew every cell and searched tables
above 512 cells again in each frame). 2000 rows, 3 columns, frame median of three runs each: resting 2.95-3.24 -> 0.66-0.67 ms,
scrolling 2.47-2.69 -> 0.71-0.72 ms (`--test perf -- find_in_preview_2000`, 2027-01-01). Tables with merged cells draw only
what is in view as well.

### Index start, non-note reconcile and folder notes

The indexer no longer sleeps a fixed 30 ms before its first scan: it waits for `Indexer::start_now`, which the frontend calls when frame 3 is out, or at most `index_start_timeout` (1 s in the binary, 0 in tests). Headless harness with the binary's settings, 20 000 notes in 200 folders, from harness creation to `IndexStatus::scanning == false`, perf profile, old and new binaries run in turn three times: cold 90.9 / 104.5 / 89.6 -> 65.7 / 63.2 / 57.5 ms, warm (index cache) 69.3 / 86.8 / 70.6 -> 47.5 / 52.6 / 45.2 ms; frames while indexing unchanged (median 0.19-0.22 -> 0.20-0.25 ms, max 1.1-3.7 -> 1.4-3.8 ms); first frame unchanged (median 4.3-4.9 -> 4.1-4.5 ms) (`cargo test -p iron-sheets --profile perf --test perf -- general::startup_ --nocapture --test-threads 1`). The harness runs frames back to back, so frame 3 comes after a few ms; in a window with vsync it comes after about 33 ms, close to the old fixed delay, but never before the first frames are out.

On Windows the walk also keeps the date and size that the folder listing already holds, so a note that matches the index
cache is not opened again to ask for them (`Item::listed`, `crates/core/src/index.rs`). 20 000 notes in 2 000 folders,
warm start until the scan is done: 367-398 -> 49-60 ms (`cargo test -p iron-sheets-core --profile perf --test it
cold_and_warm_index_20k -- --ignored --nocapture`, 9 runs each, old and new in turn, 2026-12-29); cold start unchanged
(12.6-13.5 s, reading the files). Limit: NTFS updates the listing of a hard link only when the file is opened under that
name, so a note edited through another name while the app was closed keeps its old index entry until it is opened or
changed.

A start or rescan with the same folders applies only changed, new and missing files to the index (`Worker::full_scan`);
one changed note used to rebuild it whole and with it every list made from it. 20 000 notes, one changed since the last
start, until the scan is done: 88-110 -> 58-74 ms (same test, old and new in turn, 6 runs each, 2027-01-01). A note whose
text crashes the scanner is indexed by its name only and does not stop the indexer.

On Windows the window thread runs above normal priority (`core/src/window_thread.rs`), so a frame does not wait for background work
or another program. Pinned to two cores, 20 000 known notes being scanned, 12 ms pause and 4 ms work per frame, p95: 79-130 -> 23-26 ms;
with another program busy on both cores 144-168 -> 19-20 ms (2027-01-01). The scan takes the same time. Lower priority for the index
threads was tried instead and dropped: a busy program then stopped the index almost completely. Linux is unchanged (not measured).
Measure: `cargo test -p iron-sheets-core --profile perf --test it -- frames_during --ignored --nocapture`, pinned to two cores.

Reconciling non-notes when every note is unchanged (an offline bulk add of 20 000 images to a 200-note workspace, warm start) now writes in sections of 1024 instead of one write: longest stretch a reader could not get the index lock 7.9 / 8.8 / 8.0 -> 2.6 / 3.1 / 2.0 ms, which is the level of plain hydration of the same index (the next, unchanged start: 1.5-6.0 ms with this box's noise); the scan finishes later because of the gaps between sections, 14-16 -> 26-55 ms, off the UI thread (`cargo test -p iron-sheets-core --profile perf --test it -- offline_bulk --ignored --nocapture --test-threads 1`).

Folder notes of folders that are not loaded come from the index (`Index::folder_note`, a `by_stem` lookup) instead of a background read of the hovered folder, so no folder is read just to find its note. The tree caches the answer per folder row and asks again only when the index generation changes. A folder that has a folder note shows its name underlined, so it can be told apart from a plain folder.

### Daily use in numbers

Measured 2026-12-26 on main (35b55d3), 12 cores, quiet machine. Start and memory: the real program in a virtual
compositor, medians of ten starts and three memory runs; the rest: `--test perf`, perf profile, medians of two to three
runs.

|what|result|
|-|-|
|start until the first / third frame|73 / 107 ms; with a 5 MB note 73 / 129 ms|
|memory (RSS / private) after the start|91 / 19 MB|
|with 20 notes of 20 KB / with one 5 MB note|122 / 43 MB; about 440 / 360 MB (before 2026-12-27; about 50 MB less since, see below)|
|open a 5 MB note|Source after 31 ms; Preview: first text after 22 ms, the whole note parsed after 0.4 s, all of it laid out after 5.5 s in the background|
|switch between 20 open notes|Source 0.4 ms, Preview and Split 2 ms, never above 3 ms|
|key frame, 100 KB note|Source 0.7 ms, Split 0.8 ms|
|key frame, 5 MB note|Source 1.5 ms (4.8 ms in a second test note with 236 000 rows), Split 2.3 ms, p90 11 ms (13 ms on 35b55d3; the whole-pixel places are now computed without `f32::round`)|
|scroll the preview of a 5 MB note|0.4 ms per frame|
|search in 5000 notes|done after 8-13 ms, no frame above 2.1 ms (files in the disk cache)|

Typing on in the workspace search ("needle", then "needle h") searches only the files that had hits. It searches all files
when the new text does not contain the old one, with a pattern or whole words, with another case setting, when the hit
limit was reached, and when a file or an unsaved note changed since. Windows 11, 5000 notes, best of 10, other builds
running: 107-150 ms for all files -> 2.8-3.1 ms
(`cargo test -p iron-sheets-app-core --all-features --profile perf --lib typing_on_in_5000 -- --ignored --nocapture`).

Big notes in the preview (2026-12-27): the start of a note over about 560 KB is shown in the frame in which its text
arrives, the rest follows from the parse thread; the parser shares the block list with the view instead of keeping a copy,
and the lists inside a block are cut to their size. Perf profile, before and after in turn, medians of five, 5 MB note
(`--test perf -- preview_perf::opened_5mb --nocapture --test-threads 1`):

|5 MB note|Preview|Split|
|-|-|-|
|first text|456 -> 22 ms|507 -> 49 ms|
|whole note parsed and shown|456 -> 403 ms|507 -> 454 ms|
|longest frame while opening|23.7 -> 20.1 ms|32.5 -> 37.4 ms|
|private memory (RssAnon), all laid out|327 -> 280 MB|367 -> 307 MB|
|RSS|453 -> 406 MB|494 -> 435 MB|
|frames after an edit, p90|11.6 -> 10.2 ms|12.1 -> 10.5 ms|
|key frame, median / p90|not measured|2.1 / 11.1 -> 2.1 / 10.0 ms|
|wheel frame right after opening, median / p90|0.4 / 0.45 ms, unchanged|0.5 / 0.8 -> 0.6 / 1.5 ms|

Of the 237 MB a 5 MB note adds in Preview (sampled allocations, before): block list 79, its copy in the parser 54, 15 400
different formulas 63 (their caches have limits), row heights and positions 22, the text twice 10.

Typst errors outside Split and Preview (2026-12-27): the note is compiled on the Typst worker 0.5 s after the last
change, nothing is rendered. Perf profile, one letter changed in the middle, median of nine compiles
(CPU time is the same: one thread):

|Typst note|first compile|compile after an edit|RSS of the engine|
|-|-|-|-|
|11 KB, 7 pages|25 ms|6 ms|55 MB|
|116 KB, 67 pages|234 ms|80 ms|about 330 MB|
|471 KB, 267 pages|977 ms|377 ms|about 1.3 GB|

Because of the last row Source compiles and counts only notes up to 128 KB, stops after a result with more than 100
pages, and compiles a main file for one of its parts only when that main file was shown before.

When the last Typst document is closed, the worker empties the compiler cache and gives the memory back to the system
(glibc `malloc_trim`). Before and after in turn, five runs each:

|Typst engine alone|before|after|
|-|-|-|
|RSS after closing five 110 KB notes|408 MB|57 MB|
|RSS after closing a note of 3000 pages|1475 MB|67 MB|
|compile while switching between two open notes, median|89 ms|87 ms|
|the same 110 KB note opened again after everything was closed|92 ms|219 ms|

On Windows the heap gives the memory back by itself once the cache is empty (private bytes, dev profile, 2026-12-31):
295 -> 25 MB after closing five notes with 600 headings each, 1290 -> 36 MB after 3000 pages. `HeapSetInformation` with
`HeapOptimizeResources` would free 2 to 4 MB more (18 MB after the 3000 pages), `HeapCompact` nothing: both left out.

The worker clears old entries from that cache after it has handed out a result, no longer before. From an edit to its
result, 106 KB notes, five interleaved runs each, 300 ms between edits (2026-12-27):

|Note|before|after|
|-|-|-|
|different headings and text|13 ms|12 ms|
|formulas and tables|53 ms|48 ms|
|2800 equal headings|207 ms|193 ms|
|outline, references, footnotes|504 ms|468 ms|

Tab in a table in Source view looks for the table in the whole note, once per key press: 12 ms in a 1 MB note, 48 ms in a
5 MB note (medians of nine). On a line with a `|` outside a table (code, list) the lines nearby decide: 47 -> 0.0001 ms in
the 5 MB note.

### Workspace search, daily notes, saves and presence off the UI thread

Regular expressions in workspace search (`.*` toggle beside Match case and Whole word; unlike them it is saved
in the config, `search_regex`, as the find bar's toggle is in `find_regex`): the `regex` crate (already linked through app-core) with 1 MiB program and DFA limits, `^`/`$` per line, case
and whole-word toggles apply to each match; a pattern that does not compile shows its error under the field (red
outline) and no search runs; the pattern is compiled and the search runs on the same background thread as plain text (a crash in that thread ends the search with "Search failed: …" instead of a stuck "..."); matches never start on the line break of a CRLF file. Find in note also works in
the rendered Markdown preview (count, marks, current match scrolled into view, replace off) and marks matches (and the current one) in the
split preview. The marks of each galley are computed once per (galley, query) and only rows inside the clip are painted: 5000-line code block in Preview, query `e` (40 000 matches), perf profile, three runs, before -> after: idle frame 740 / 717 / 681 -> 0.90 / 0.53 / 0.55 ms, scrolling 728 / 836 / 696 -> 0.81 / 0.61 / 0.63 ms (no find: 0.36 ms). `cargo test -p iron-sheets --profile perf --test perf -- preview_perf::find_in_preview_5000_line_code_block --nocapture --test-threads 1`. Dragging a file over
the editor shows the drop caret under the pointer and the link to insert as faint text in a box just right of it,
drawn over the note (the text is not moved, so the caret follows the pointer one character at a time in both
directions).

Opening a workspace search hit (`Command::OpenHit`: path, line, column in characters, length in bytes) puts the caret at the match and marks the matched text (`Tab::hit`, a `HitMark` with byte range, the caret it set and the document version; resolved when the note has loaded if it was not open). F3 / Enter in the find bar mark the match they select the same way (Find in the rendered preview pulses its current match). The editor (Source, Live) paints the range like the find marks (`paint_range`); the Markdown preview places it with the caret mapping (`caret::locate` for start and end), so markup around the match does not shift it, and in Preview mode scrolls the block into view. The mark pulses three times in 0.9 s (the mark grows by up to 3 px on every side and shrinks back, same colour, `anim::hit_pulse` + `anim::hit_rect`) and then stays as a steady orange fill rather than fading, so the hit can still be found after the eye has moved; it goes away with the next caret move, edit or jump. Repaints are requested only during the 0.9 s. Settings > Appearance > Animations, "Pulse search hits when jumping" (`anim_search_hit`, default on; the Animations master switch also turns it off): off keeps the mark without the pulse. Frame cost, 100 000-word note, perf profile, one run each (`cargo test -p iron-sheets --profile perf --test perf -- uxperf_search_hit --nocapture --test-threads 1`): idle after a plain line jump, before -> after, Source 0.26-0.28 -> 0.18 ms, Split 2.48-3.05 -> 2.35 ms, Preview 2.33-2.96 -> 2.25 ms (medians; the preview is still filling its layout cache in that window); after the hit jump, frames while pulsing Source 0.18, Split 0.22, Preview 0.21 ms and with the steady mark 0.18 / 0.22 / 0.19 ms (medians), so the mark costs no measurable frame time.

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
A note with any non-ASCII letter used to be folded character by character. A plain ASCII needle now takes the byte path
there too (only a needle with `k` in a text with the Kelvin sign does not): 32 notes of 1 MB with one umlaut 17.3 / 17.1
-> 9.7 / 10.0 ms, plain notes 10 ms (`bench_search_large_notes_with_an_umlaut`, `perf` profile, 2027-01-01). With
20 000 small notes opening the files dominates and the gain is about 2%.

Opening a daily note (check, template read, folder and file creation) runs on a worker; the tab opens through the
prefetch once it reports back. A save worker that cannot start is reported as a failed save (the note stays dirty and
autosave retries) instead of writing on the UI thread. A peer's presence flood is coalesced in the transport: one event
and one UI wake-up until the UI takes the newest presence (200 presence frames back to back: 1 event, 1 wake-up).

### Changes on disk, followed links and typing in big notes

Perf profile, test binary `perf`, 3 runs each, before -> after. "Before" is the same test with the code path the app
used until now (the synchronous `DocStore::reload` and a fresh state without the link prefetch).

A file event for an open note read the note on the UI thread and the next frame rebuilt its line index. Now the
prefetch worker reads it and computes the line starts and counts (`DocStore::reload_async`), and the frame that installs the text is the only cost left
(`editor_perf::reload_1mb`, `editor_perf::reload_5mb`, Source view, medians of 3 runs of 6 samples each):

|note|UI thread per reload, before|after|time until the new text is in the note|
|-|-|-|-|
|1 MB|0.3-0.4 ms read + 2.6-2.7 ms frame|0.5 ms + 0.2 ms frame|3-4 ms|
|5 MB|1.7-2.0 ms read + 12.0-12.9 ms frame|2.1 ms + 0.4 ms frame|14-16 ms|

The worst stall per change of a 5 MB note went from 12-14 ms to 2.1 ms; the change is on screen about one frame
later than with the blocking read.

A reload is an undo step since 2026-12-25. The reader thread compares the texts and hashes the new one, so the longest
step on the UI thread got shorter (`ui_thread_time_of_the_reload_command_at_5mb`, app-core, perf profile, 5 MB note,
medians of 3 interleaved runs of 6 reloads each):

|what changed on disk|before|after|
|-|-|-|
|nothing|0.33 / 0.30 / 0.32 ms|0.02 / 0.02 / 0.02 ms|
|a word in the middle|0.27 / 0.33 / 0.32 ms|0.02 / 0.02 / 0.02 ms|
|every paragraph|0.32 / 0.33 / 0.32 ms|0.02 / 0.02 / 0.02 ms|

Without a snapshot of the old text (edited less than 0.3 s ago, or the second change in a row) the UI thread compares:
0.50 / 0.52 / 0.41 ms, 0.48 / 0.60 / 0.42 ms and 0.72 / 0.65 / 0.70 ms.

The notes the active note links to are prefetched, one per frame while the reader is idle. A link followed from the cache opens in the frame of the click
(`editor_perf::link_open_20kb`, `editor_perf::link_open_1mb`, median of 7):

|linked note|frames in the loading state, before -> after|wall time until open, before -> after|
|-|-|-|
|20 KB|2-3 -> 0|9.7 / 10.4 / 12.2 -> 6.7 / 7.8 / 8.2 ms|
|1 MB|2 -> 0|11.4 / 11.7 / 13.8 -> 10.0 / 10.7 / 13.4 ms|

Split view of a big note: the idle layout pass no longer runs in the 150 ms after a keystroke. Keystroke at the end of the note, `editor_1mb_split`, `editor_5mb_split`,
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

### Long tables in the preview

A table is one block, so its layout and painting were not limited to what is visible. Now only the rows in the pane are
painted (all of them while the find bar is open or when cells span rows or columns), a cell whose text fits its column
is laid out once instead of twice, and after an edit only the changed cells are laid out. Tables of 6 columns with links and emphasis, perf profile, before and after run in
turn, medians of 5 runs (`feel_perf::a_long_table_opened_scrolled_and_typed_in`), Preview / Split:

|rows|what|before|after|
|-|-|-|-|
|200|key frame|18.8 / 17.6 ms|1.6 / 1.8 ms|
|200|longest frame while opening|21.1 / 21.7 ms|11.2 / 13.4 ms|
|1000|idle frame|1.5 / 1.6 ms|0.2 / 0.3 ms|
|1000|longest frame after typing|97 / 94 ms|2.2 / 2.5 ms|
|1000|longest frame while opening|82 / 87 ms|44 / 45 ms|
|5000|idle frame|17.4 / 16.1 ms|0.3 / 0.4 ms|
|5000|longest frame after typing|440 / 435 ms|10.4 / 10.6 ms|
|5000|longest frame while opening|451 / 422 ms|225 / 207 ms|

Equal cells share one layout: a table of 1000 columns and 500 rows with one written cell per row takes one frame of
50 ms instead of 434 ms and 160 MB instead of 274 MB (`preview_perf::wide_table_with_one_pipe_rows`, 5 runs each).
Since 2026-12-28 a row keeps no cells after its last written one (the preview, copying and exports fill them up again):
longest frame 50.5 -> 18.5 ms, shown after 221 -> 167 ms, peak memory +159 -> +113 MB (same test, old and new program in
turn, medians of 5 runs, perf profile).
Pictures in rows up to one pane height away are loaded ahead, no longer those of the whole table: 60 rows with a
picture of 900x600 each, 6 instead of 60 pictures decoded after opening, wheel frame 0.28 -> 0.23 ms
(`feel_perf::a_table_of_60_pictures_scrolled`, 5 runs each).

### Typing low in a long table

The editor asks for each line it draws whether the line is in a table, and highlighted every table row above it again to
find out. Going back over the rows now stops at the first one that decides it, mostly the row directly above. Table of
5000 rows, caret in the middle, old and new program in turn, medians (and range) of 5 runs, perf profile
(`feel_perf::a_long_table_opened_scrolled_and_typed_in`):

|what|mode|before|after|
|-|-|-|-|
|key frame|Split|43.1 ms (43.0-43.5)|0.93 ms (0.92-0.94)|
|key frame|Live|83.54 ms (83.48-83.85)|0.89 ms (0.89-0.90)|
|wheel frame|Split|3.2 ms (3.1-3.2)|1.9 ms (1.9-1.9)|
|wheel frame|Live|5.59 ms (5.57-5.73)|2.51 ms (2.47-2.52)|

In a table whose rows do not start with `|` it goes back to the delimiter row: 0.55 -> 0.065 ms per asked line below
2500 rows (one run, 1000 repeats). Since 2026-12-28 the answer for one line is where the search for the next one stops,
until the next edit, so a screen costs one way up: 40 lines below 100,000 such rows 48.5 -> 1.23 ms (medians of 5 runs,
old and new program in turn, perf profile; `cargo test -p iron-sheets-md --profile perf --test it asked_line_time --
--ignored --nocapture`).

### Long code blocks in the preview

Over 95 % of the time of a long code block went into shaping its lines, all of them again after every change. Now an
unchanged line keeps its layout, and lines outside the view are laid out over the next frames, 4 ms each (or as long as
splitting the block into lines takes, if that is more); until then they take their exact place, so the page does not
move. Lines of about 65 characters; the block of 1000 lines is coloured, the longer
ones are above the limit for colours. Old and new program in turn, medians of 5 runs
(`feel_perf::a_long_code_block_opened_scrolled_and_typed_in`), Preview / Split:

|lines|what|before|after|
|-|-|-|-|
|1000|longest frame while opening|63 / 69 ms|12 / 14 ms|
|1000|longest frame after typing|76 / 78 ms|5.6 / 6.7 ms|
|5000|longest frame while opening|118 / 113 ms|18 / 13 ms|
|5000|longest frame after typing|148 / 114 ms|2.8 / 2.9 ms|
|50 000|longest frame while opening|1479 / 1130 ms|189 / 74 ms|
|50 000|longest frame after typing|1575 / 1216 ms|28 / 29 ms|

The other frames did not change. A block of 50 000 lines takes at least 3 s of frames of about 43 ms until all its
lines are laid out, where it used to be one freeze.

### Applying an edit to the text of a big note

`Doc::apply_raw` puts all edits of one step into the text with one move of the tail: a single edit replaces its range,
several rebuild only the part from the first to the last one. 20 MB note, median per key, dev profile
(`edit_cost_in_a_20mb_note`; before: two runs, after: three runs, 2026-12-23):

|carets|before|after|
|-|-|-|
|1|1.84 / 1.71 ms|1.85 / 1.72 / 1.79 ms|
|4|6.38 / 7.56 ms|1.78 / 1.72 / 1.79 ms|
|5|1.73 / 1.83 ms|1.80 / 1.78 / 1.78 ms|
|40 close together|2.29 / 1.81 ms|1.79 / 1.79 / 1.79 ms|
|40 all over the note|3.18 / 4.82 ms|2.75 / 2.77 / 2.73 ms|

A step is kept for undo whatever its size: the byte bound drops older steps, and the newest one may exceed it alone, so
replace-all in a huge note can be undone.

### Index generation, tag index and completion triggers

Perf profile unless noted; "before" is the same test with the old behaviour forced.

The indexer bumped its generation for every change batch, so one typing pause did it twice (the re-index of the buffer,
then the save) and every cache keyed on the generation was rebuilt: quick-open's candidates on the UI thread, the
backlink map, the wiki completion snapshot, the virtual-link dictionary. A note whose title, headings, links, tags
and aliases are the same as before now only has its mtime and size refreshed. What that means at 50 000 notes
(`command::tests::typing_pause_at_50k_notes_keeps_the_index_generation_and_the_palette_cache`, 3 runs):

|typing pause, then quick open|before|after|
|-|-|-|
|generation bumps after the re-index / after the save|1 / 1|0 / 0|
|first quick-open keystroke after the pause|27.6 / 24.9 / 24.6 ms|0.6 / 0.3 / 0.4 ms|

The cases are asserted in `iron-sheets-core` (`indexer_keeps_the_generation_when_nothing_linkable_changed`): prose
typing, saving the indexed text, an identical rewrite and a repeated event for a known plain file do not bump; a new
link, an outside change and a new file do, and a later rescan does not read the saved note again.

A text whose links and headings only moved to other lines (Enter near the top of a note) keeps the generation too; the
link generation rises when links moved, so the links view and backlinks show the new lines. First quick-open results
after such a pause, 10 000 notes: 29.9 / 17.3 / 16.6 -> 26.1 / 5.0 / 3.3 ms (the same test with
`state_with_many(10_000)`, test profile, 2027-01-01).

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

The Tags sidebar view lists `Index::all_tags()` (built once per index generation, the same list as quick open's `#` mode), read with `try_read` and drawn as a virtualized list.

### Quick open, outside changes and reloads off the UI thread

Perf profile, 50 000 notes unless noted, old and new test binaries run alternately three times; ranges are over the runs.
Repeated three times on the finished code: first query 0.02-0.05 ms on the UI thread with rows after 50-54 ms, readers
locked out for at most 3.5 ms, a folder move 0.03-0.05 ms, next searches 0.02-0.06 ms (one of 0.27), Reload at most
0.45 ms.

Quick open builds and ranks on a worker above 2 000 files (`cargo test -p iron-sheets-app-core --profile perf --lib -- --ignored palette_rebuild_time quick_open_while --nocapture --test-threads 1`):

|UI thread|before|after|rows shown after|
|-|-|-|-|
|first query after an index change|39.7-42.2 ms|0.00 ms|53-62 ms when typed at once on opening|
|keystrokes "no" ... "note 123"|10.4-14.6 ... 1.5-2.1 ms|0.00-0.01 ms|12-16 ... 2 ms|
|first query while scanning, 50 000 loaded tree files|35.7-44.0 ms|2.2-3.2 ms, one outlier of 13.5 ms|62-75 ms|

Settings in the command palette (generated rows: one per on/off setting, one per choice of a choice setting, one per
Settings page, `crates/app-core/src/setting_cmds.rs`): ranking the command rows per keystroke, best of 20,
`cargo test -p iron-sheets-app-core --profile perf --lib -- --ignored command_rows_rebuild --nocapture --test-threads 1`:
before 0.009 / 0.013 / 0.007 / 0.004 ms, after 0.021 / 0.049 / 0.039 / 0.027 ms (queries "", "s", "show",
"show line numbers"; the titles are translated and the config cloned once per rebuild, only while the palette is open
in command mode).

Outside changes, 5 000 notes in a workspace of 10 000
(`cargo test -p iron-sheets-core --profile perf --test it -- --ignored outside_changes --nocapture`):

|event|longest time readers are locked out|index up to date after|
|-|-|-|
|a folder appears|12.6-13.6 -> 3.0-3.9 ms|20-21 -> 18-21.5 ms|
|a folder event, nothing changed|7.5-10.1 -> 0 ms|15-19 -> 21.6-22.4 ms|
|a folder is removed|12.3-12.9 -> 1.9-2.2 ms|14 -> 13.4 ms|
|5 000 notes changed one by one|0.1-0.6 -> 1.5 ms|119-128 -> 25-26 ms|

The same on the UI thread: 5,000 files of an open folder are removed at once, ten of them open
(`general::a_frame_with_5000_removed_files`, three interleaved runs), the frame that handles the events: 24 -> 6-7 ms with 100
remembered positions, 299-312 -> 5-6 ms with 2,000. All of them back within 5 s: 5-7 ms.

Start measured again after nine packages (2026-12-28, b3bed35 against this build, six interleaved runs, perf profile, no
window: `App::new` and the frames alone, frames 16 ms apart; `start_perf::start_*`): `App::new` 0.8 ms and first frame
3.5 ms (before 0.9 / 3.8), longest of the next 30 frames 0.3 ms; with 20,000 notes 0.9 / 4.2 ms without cache and 0.5 /
3.5 ms warm, longest later frame 0.9 ms, index ready 53 / 43 ms (before 55 / 43); all within noise. A session of 100 tabs: first frame 4.8 ms, later frames at most 1.0 ms.

Memory while typing (2026-12-28): 1500 keys into one line or formula, perf profile, private memory (RssAnon + VmSwap)
of a process without GPU, one pixel per point, one run each (`start_perf::start_loops -- --ignored`, `LOOP=<kind>`, b3bed35 against this build; the pictures the
GPU holds are not in it):

|typed into|before|after|
|-|-|-|
|a long display formula, Split|31 -> 1181 MB|31 -> 353 MB, still rising slowly|
|a table row, Split|27 -> 156 MB|27 -> 45 MB|
|a Mermaid label, Split|28 -> 137 MB|28 -> 37 MB|
|a Typst note, Split|43 -> 183 MB|44 -> 68 MB|
|one paragraph, Live|27 -> 163 MB|27 -> 51 MB|

Three stores were limited by count, not by size: the editor kept the last 1024 laid-out versions of a line (now it drops
the old ones after 64 KB of new lines, or the length of the note: `KEPT_BYTES`), the formula store kept 4096 pictures
nobody showed (now only as long as something shows them), and the preview kept 600 layouts and 400 textures (their
pictures now count: 64 MB each, `MATH_TEXTURE_BYTES`, `BlockLayout::text_bytes`). The Typst compiler cache drops what the
last 192 formulas did not use, instead of 1344, when no Typst note is open. Key frames are unchanged (b3bed35 against this
build, five interleaved runs, medians: 100 KB note Split 0.73 -> 0.72, Source 0.63 -> 0.63, Live 0.68 -> 0.67 ms, 100 KB
of formulas Live 2.32 -> 2.30 ms, 100,000 lines below an unclosed `$$` in Split 5.68 -> 5.66 ms). Opening and closing 1000 notes, ten at a time: 32 MB after 200, 35 MB after 1000.
A day in a script (`start_perf::start_day`: 2000 notes, 30 rounds of opening five kinds of notes, typing, searching and
closing all): 31 MB after the start, 85 MB after the first round, 99 MB after 26, 95 MB after 31.

One owner per path in the index: 72.5 -> 57.8 MB of live heap after a warm start, 89.4 -> 74.7 MB after a cold one
(release build, counting allocator in a throwaway program, so no command here);
repeated on the finished code with other notes and shorter paths, three identical runs: 59.7 -> 49.5 MB and 74.4 -> 64.2 MB.

Moves and searches (`cargo test -p iron-sheets-app-core --profile perf --lib -- --ignored ui_thread_time_of --nocapture --test-threads 1`):
moving a folder of 100 notes takes 22.8-24.8 -> 0.03-0.05 ms on the UI thread before the rename (longest later frame step 0.2-0.4 ms) and is done after 22.8-24.8 -> 18.4-26.0 ms; starting a
search takes 5.9-7.5 -> 3.1-3.9 ms the first time and 8.5-17.9 -> 0.04-0.12 ms for the next queries. The Reload command on a
5 MB note takes 10.4-17.3 -> 0.3-0.6 ms in its longest frame step (five reloads per run).

Links of a renamed note, 2,000 linking notes, every write flushed to the disk (NVMe, btrfs; three interleaved runs of
`TMPDIR=<folder on a real disk> cargo test -p iron-sheets-app-core --profile perf --lib -- --ignored time_to_update --nocapture`):
one thread 9.15-9.35 s; with 4 threads 3.2-4.5, 8 threads 2.1-2.2, 16 threads (used) 1.1 s.

Dragging 50 selected notes that link to each other into a folder, 2,000 notes (same command with `time_to_drag`, frames 16.7 ms apart,
three interleaved runs): all moved after 0.02 s and all links right after 0.16-0.20 s, longest frame 3.9-4.6 ms. Before, each note was
planned from an old index: 77-99 notes with a dead link and 20 errors.

JSON and the index cache, why they stay on `serde_json` and `postcard` (release build, medians, throwaway program with sonic-rs 0.5 and simd-json 0.15):

|input|serde_json|sonic-rs|simd-json|part of|
|-|-|-|-|-|
|config.json, 11 KB|0.05 ms|0.06 ms|0.04 ms|startup|
|workspace with 100 tabs, 111 KB|0.19 ms|0.16 ms|0.19 ms|startup|
|Excalidraw scene, 1 MB|2.2 ms|2.4 ms|3.7 ms|14.7 ms from text to SVG|
|Excalidraw scene, 10 MB|22.3 ms|24.1 ms|32.2 ms|150 ms from text to SVG|

Decoding the 5.6 MB index cache of 50 000 notes takes 16-24 ms on one thread, in 51 chunks of at most 1.2 ms that the app
decodes on its pool; all notes are queryable after 94-109 ms and reconciled with the disk after 125-142 ms.

### Overlapping workspace roots

A folder inside another root (or around one) can be added as a root (`Workspace::add_root` no longer refuses it; `AddRoot::Nested` is kept but never returned). Every file belongs to its innermost root and is indexed, watched, searched and counted once: the index walk of an outer root does not enter a folder that is itself a root (`nested_roots` in `crates/core/src/index.rs`; a subtree rescan also walks the roots inside it), the Linux watcher walk skips root folders the same way and on Windows/macOS only roots not inside another root get a recursive watch (`crates/core/src/watch.rs`), nested-repo discovery dedups (`crates/app-core/src/git/discovery.rs`). The warm-start fast path (no note read when the cache matches) now also holds for nested roots. The file tree shows the inner folder under both roots; the rows of the same path get different widget ids per shown root (`item_row`), reveal picks the row under the innermost root. Tests: `index::tests::a_file_under_nested_roots_is_indexed_once_under_the_innermost_root`, `watch::tests::a_change_under_nested_roots_is_reported_once_and_survives_removing_either_root`, `tree::tests::a_nested_root_shows_twice_and_reveal_picks_the_innermost_root`, UI `roots_overlap` (screenshots `roots-overlap-tree`, `roots-overlap-search`).

Cold index scan, no cache, 10 000 notes (`outer/` 100 folders x 50 notes, `outer/inner/` another 100 x 50), perf profile, best of 5, 12 threads, two runs each (the machine was building other crates meanwhile, so the "before" numbers are noisy):

| roots | before | after |
|-|-|-|
| `outer` | 30-45 ms, 10 000 reads | 22-23 ms, 10 000 reads |
| `outer` + `outer/inner` | 45-67 ms, 15 000 reads | 20-21 ms, 10 000 reads |

Before, the inner subtree was walked and read twice (the index map deduped the entries, but every note in it was read and scanned again).

### App icon

Windows takes the icon from the `.exe` resource (`crates/app/build.rs`). On Linux, `assets/iron-sheets.desktop` and
`assets/icon.{png,svg}` are installed via `scripts/install-linux.sh` (or a distro package) into
`<prefix>/share/applications/` and `<prefix>/share/icons/hicolor/`; the window sets `app_id = "iron-sheets"` so
Wayland task bars and launchers match that entry without the binary writing desktop files at runtime.

### Icons

Toolbar, tab, sidebar and file tree icons are glyphs of the Phosphor icon font (Regular, MIT) through `egui-phosphor`
0.15, cut at compile time to the 52 glyphs used (13.5 KB in the binary; the whole font is 488 KB); `ActualSize`,
`Word` and `Regex` have no Phosphor glyph and stay hand-drawn. The font is registered with
the other fonts in `theme::install_fonts`, before the first frame. Cost (perf profile, old and new test binaries run
in turn three times, medians): first frame of a fresh harness 3.99 / 4.06 / 4.05 -> 4.32 / 4.54 / 4.33 ms (+0.3-0.5
ms: the icons of the first frame are rasterized into the atlas once); idle frame with 3 leaves and 60 tabs
0.33 / 0.34 / 0.34 -> 0.32 / 0.32 / 0.32 ms; file tree idle frame (180 rows) 0.19 / 0.19 / 0.19 -> 0.17 / 0.17 /
0.17 ms (a cached glyph is cheaper than the stroke shapes) (`general::startup_first_frame`,
`dock_perf::dock_idle_frame_three_leaves_sixty_tabs`, `uxpolish_perf::uxperf_file_tree_nested_idle_frame`). A rebuild
of `ui-egui` evaluates the subset: about 0.1 s more (stub crate, dev profile, 190 vs 95 ms).

### Callouts

Obsidian callouts `> [!type]` in the preview: every type has a colour group shared with the editor's Live view (`theme::callout_color`; note/info/todo blue, abstract/tip cyan, success green, question/warning orange, failure/danger/bug red, example purple, quote grey). `> [!type]-` starts folded and `> [!type]+` open; a click on the title (with its ▸/▾ arrow) folds or opens it. Folding is one pass over the blocks when the document or a fold changes (`layout::folds`), folded blocks take no height and are not laid out.

### Folding headings

A heading (`#` to `######`, or a text line over `===` / `---`; not in a code fence or front matter) folds everything up to the next heading of the same or higher level. Source and Live have a 14 px fold column left of the text in Markdown notes (`editor/fold.rs`: the triangle shows while the pointer is on the heading's row and always while folded); the preview draws the same triangle in its left margin; a folded heading ends with a "…" marker (a click opens it). Palette: "Fold all headings" (`edit.fold_all`), "Unfold all headings" (`edit.unfold_all`), "Toggle fold at caret" (`edit.toggle_fold`, the heading whose section holds the caret). The folds belong to the note (`Doc::folds`, `crates/app-core/src/fold.rs`), so the editor and the preview of a note show the same folds; they are kept by the place of the heading's last line and follow edits; only deleting that line or "Unfold all headings" drops one. The session keeps every open tab's folds as (line, hash of the heading's text) (`TabState.folds`); a note reopened, reloaded after a change outside, or restored folds the nearest heading with that text and leaves the rest open. While its line is no heading (an open code fence or comment above, a deleted `#`) the text shows and the fold sleeps, also in the session; it returns with the heading. A fold that hides a caret moves that caret to the end of the heading line; a caret moved into a fold (typing, arrows, find, go to line, outline) opens every fold that hides it.

How it stays cheap: the hidden byte ranges are computed once per (text version, fold change) and cached (`Folds::hidden`); in the editor a hidden unit gets an empty galley (no layout, zero height, `LineCache::apply_hidden`), so the virtualized unit list, the scroll map (`PaneScroll.map`: a hidden line maps to the fold's y) and scroll sync keep working unchanged; the preview gives hidden blocks height 0, skips them in layout and painting, and folds the hidden flag into the block hashes so only the changed run is re-measured. Without folds nothing runs per keystroke beyond an empty-slice compare.

Cost, perf profile, 100 KB note (one heading per section), keystroke / caret-down frame medians. Interleaved before / after, no folds, Source: typing 0.79 0.82 0.51 / 0.87 0.72 0.54 ms, caret down 0.56 0.58 0.30 / 0.57 0.50 0.31 ms (noise). Three runs after: Source typing 0.90 0.90 0.96 ms, Split 1.10 1.07 0.97 ms; with every heading folded (`PERF_FOLD_ALL=1`, the caret's section opens) Source 1.14 1.22 1.04 ms, Split 1.28 1.38 1.01 ms, caret down 0.58-0.85 ms, idle 0.24-0.43 ms: the fold ranges, the editor's hidden flags and the preview's hidden blocks are rebuilt per edit while folds exist (O(note), about 0.1-0.3 ms here). Live was not measured (`perf_typing_100k_live` panics at HEAD on a missing glyph).

Finding the end of a folded section in a 5 MB note under one heading, per keystroke (release, best of 30, standalone build of `fold.rs`; without underlined headings -> with them, first version -> now): prose 3.3 -> 7.1 -> 2.6 ms, very short lines 12.7 -> 27.0 -> 8.4 ms.

Keeping folds in place while typing above them (5 MB note, fold at the end, perf profile, best of 20, `fold::tests::typing_above_folds_in_a_5mb_note`): text in a line under 0.001 ms (the folds shift; was a scan of up to 9 ms per key), a line break or a changed line kind still scans: prose 1.2 ms, very short lines 7.9 ms. A shift is only used when the edited lines keep their kind; a test compares it with a full scan over 32,000 random edits. Typing no longer marks the session as changed; the new lines are written with the next real change and on quit.

Tests: `fold::tests` (app-core), `folding_moves_a_caret_out_of_the_hidden_section_and_toggles_at_the_caret`, `folded_units_take_no_height_or_layout_and_come_back_when_unfolded` (paragraphs), kittest `heading_fold::*` (screenshots `heading_fold_Source`, `heading_fold_Live`, `heading_fold_preview`, `heading_fold_split_sync`).

### Indent guides

Settings > Editor > "Indent guides" (`indent_guides`, off by default): while painting a visible line, the editor reads the leading spaces and tabs of that line's already laid-out galley (so Live mode's substitutions are respected) and draws one 1 px line per full indentation level (tab width, no cap on the number of levels) at the glyph x of that level's first column, the height of the line including wrapped rows. A blank (or whitespace-only) line between two indented lines carries the guides of the smaller of its two neighbours (VS Code), found among the visible units while painting (`Guides` in `view.rs`), so it stays O(visible lines); a blank line at the edge of the view has no guide until its neighbour scrolls in. No per-keystroke whole-document work: only the lines in view are looked at. Keystroke frame, perf profile, 100 KB note of nested lists and code fences, caret in the middle (`bignote_perf::keystroke_indent_guides_100k`, median of 120, three off/on rounds in one run): before the painting code existed (flag on but inert, loaded machine) off 0.59 / 0.61 / 0.60 vs on 0.58 / 0.60 / 0.60 ms; with the painting off 0.32 / 0.35 / 0.33 vs on 0.34 / 0.37 / 0.33 ms, within noise. `keystroke_100k` (guides off): 0.71 -> 0.40 ms (different machine load; the off path is one bool test per visible line). Screenshots: `indent_guides::indent_guides_paint_in_source_and_live_only_when_on`; `guides_carry_across_blank_lines`, `guides_for_deep_indentation` (24 levels). Perf profile, load average 4-11, base (main before these changes) run between two runs of the new build, medians in ms: `keystroke_indent_guides_100k` guides on, three rounds: 0.58 / 0.43 / 0.42 (base) vs 0.33 / 0.33 / 0.32 and 0.36 / 0.60 / 0.45 (unbounded levels and the blank-line carry); off 0.41 / 0.56 / 0.43 vs 0.32 / 0.32 / 0.31 and 0.32 / 0.59 / 0.43: within noise.

### Minimap

Settings > Editor > "Minimap" (`minimap`, off by default), "Minimap width" (`minimap_width`, 40-200, default 80), "Minimap zoom" (`minimap_zoom`, 0.5-4, default 1: row height 2 points and column width 1 point times the zoom) and "Render characters as blocks" (`minimap_blocks`, default on; off draws one bar per line in the colour most of its characters have). A strip at the right edge of the Source and Live editor (Markdown, Typst, code files; not in nested embeds, not when the pane is narrower than three times its width), `crates/ui-egui/src/editor/minimap.rs`. One row per source line (the editor's `LineCache` units without folded ones and without the continuation units of lines over 20 000 characters, `LineCache::row_units`, built only when the note has either and cached with its hash in the layout until a fold changes, the unit count changes or a long line is split differently, so caret-blink and typing frames reuse it, `row_units_are_cached_until_units_or_folds_change`; the row <-> editor y mapping goes through the editor's own `ys`), colours from the editor's highlighter (`lazy_sections` without decorations; in Live with the Live styling, so concealed markup takes no columns and a rendered block (table, display math, image, embed) is one neutral bar; the BigSource path for notes above the highlight limit, plain line-length blocks where that has no colours). A row is reused while typing only when its text, its highlighter tokens (`Sections::context`, the line's Markdown tokens, so opening a code fence or a `$$` block recolours the lines below at once) and its Live state are unchanged. A line wider than the strip is cut at its edge (as in VS Code; a lower zoom shows more columns). The slider is the visible part (editor y -> fractional unit); a click centres that row, dragging the slider scrolls (pointer delta x max offset / track), the wheel over the strip scrolls the editor. The scroll is requested like PageDown does it (`PaneScroll.force`, `follow` cleared, the editor's own-scroll flag set), so the next frame, after the editor has moved, reports it as a user scroll and Split scroll sync moves the preview. When the note has more rows than the strip is tall, the minimap scrolls proportionally to the editor (VS Code). Find matches, Git change marks (left 2 points) and collaborators' carets are drawn in the visible rows and, when the note has more rows than the strip is tall, also on a 3-point ruler at the strip's right edge that maps all rows (folded lines skipped, like the rows and the slider; `ruler_marks_skip_folded_lines_like_the_rows`) to the strip height (VS Code's overview ruler; one mark per pixel row). Nested embed editors have no minimap by design: an embed box is a few lines tall and scrolls with its host.

How it stays cheap: only the visible rows are summarised (about 300 for a 620-point strip), cached per (doc version, first row, row count, style epoch, theme, highlight path, mode, columns, tab width, fold and zoom) in the tab's editor cache entry; after an edit a row whose hash of text, line tokens and Live state is unchanged reuses its runs, so a keystroke calls the highlighter for the rows it changed only (rows are still recoloured from the highlighter 0.4 s after typing stops, for code colours that arrive later: a `request_repaint_after` for the remaining time is kept while that is pending); when only the window moves (same version) rows are reused by unit index, which is exact. The rows' mesh (one batched `Mesh` of coloured rects) is kept in an `Arc` and rebuilt only when the rows are refilled (a fill counter) or the strip position changes, so caret-blink frames reuse it; marks are a second small mesh. Git marks are looked up per visible row (`line_of_unit`, then a binary search in the sorted hunks; a deleted hunk marks the line above it, as the gutter does), so folded lines and long-line chunks land on the right row; the slider is clamped to the strip, and on a note shorter than the strip a drag moves the view row by row with the pointer; nothing is proportional to the note's length per frame.

Keystroke frame, perf profile, caret in the middle, Source, median of 120 (`bignote_perf::keystroke_minimap`, two off/on rounds, load average 8-10 from parallel builds, after the mesh cache): 2,000 lines (76 KB) off 0.39 / 0.37 vs on 0.48 / 0.48 ms (following 0.30 / 0.25 vs 0.28 / 0.28, idle 0.26 / 0.30 vs 0.53 / 0.45); 100,000 lines (3.9 MB, BigSource path) off 1.40 / 1.34 vs on 1.43 / 1.41 ms (following 0.31 / 0.27 vs 0.28 / 0.29, idle 0.39 / 0.38 vs 0.31 / 0.32). After the review fixes (fill counter in the mesh key, settle repaint; load average 10-14): 2,000 lines off 0.63 / 0.61 vs on 0.83 / 0.82 ms, 100,000 lines off 2.28 / 2.34 vs on 2.47 / 2.56 ms. An earlier run without the mesh cache under load average 18-20: 2,000 lines off 0.66 / 0.68 vs on 0.91 / 0.89 ms, 100,000 lines off 1.77 / 2.22 vs on 2.44 / 2.50 ms. Before the row reuse every edit re-summarised all visible rows (311 highlighter calls, 0.45-0.85 ms measured inside `fill`); deferring that to the next frame alone did not lower the keystroke frame. Tests: `minimap::tests` (ui-egui: run summary, proportional scroll, unit <-> y mapping), kittest `minimap::*` (strip only when on, click jumps to the row, slider drag and wheel scroll, a click in Split moves the preview, rows recolour at once when an edit changes later lines, zoom, folded sections take no rows, the ruler, the Live look; screenshots `minimap_source`, `minimap_live`, `minimap_clicked`, `minimap_dragged`, `minimap_split`, `minimap_recoloured`, `minimap_zoom`, `minimap_folded`, `minimap_ruler`, `minimap_look_Live`). Perf profile, load average 4-11, base (main before these changes) run between two runs of the new build, medians in ms: `bignote_perf::keystroke_minimap` (zoom 1, ruler on because the notes are taller than the strip, token hash per refilled row): 2,000 lines on 0.93 / 0.79 (base) vs 0.54 / 0.49 and 0.49 / 0.49 (off 0.48 / 0.43 vs 0.45 / 0.36 and 0.36 / 0.35); 100,000 lines on 1.79 / 1.43 vs 1.63 / 1.61 and 1.56 / 1.55 (off 1.67 / 1.43 vs 1.38 / 1.36 and 1.33 / 1.30). The ruler walks one row of the strip per pixel with a binary search into the matches, not the note.

### Readable line length in the editor, whole-line code background

Settings > Editor > Layout:
- "Readable line length in editor" (default off): the Source, Live and Split editors wrap in a centred 900 px column, the width the Markdown preview uses. The gutter moves with the column; caret, clicks, selection, peers and the scroll map all use one offset (`Env::inset` in `editor/view.rs`), presses in the right margin (and the left one when no gutter is shown) still reach the editor. "Toggle preview full width" (`view.full_width`) turns the column off in the editor and the preview together. Needs "Wrap long lines"; embedded editors keep their box width.
- "Code block background in Source view" (default "Behind the text only", as before): "Whole line" fills the row behind each fenced code block in the Source and Split editors, the way Live does (`Live::paint`; Source then keeps the Live block scan, as it already does for embed boxes). Tests: `readable_width::*` (kittest, screenshots `readable_source`, `readable_live`, `readable_split`, `readable_code_whole_line`), `editor_render_options_default_off_and_roundtrip`.

Cost, perf profile, sidebar hidden so the column is active (`PERF_NO_SIDEBAR=1`, `PERF_EDITOR_RENDER=1` turns both settings on), three interleaved runs, keystroke frame median before / after off / after on: 100 KB fences Source 0.88 0.84 0.87 / 0.88 0.87 0.87 / 0.89 0.91 0.89 ms; 100 KB Source 0.85 0.89 0.95 / 0.85 0.93 0.86 / 0.88 0.87 0.92 ms; 100 KB Split 1.14 1.10 1.01 / 1.15 1.10 1.15 / 1.03 1.08 1.03 ms; caret down and idle frames unchanged (0.50-0.59 and 0.17-0.21 ms Source). Within noise: the per-frame additions are one subtraction for the inset and, with "Whole line", one block lookup and rectangle per visible code row. Live was not measured: `general::perf_typing_100k_live` and `perf_typing_100k_blocks_live` panic before and after where the test fonts miss a glyph.

### File tree menu, hidden files and indent

- "Open in default app" in the tree menu runs the existing `OpenExternal` command (the `open` crate). "Reveal in file manager" selects the item: Windows `SHOpenFolderAndSelectItems` (asks the running Explorer instead of starting another `explorer.exe`; `explorer /select,"<path>"` when that fails; type-checked only, not run on Windows); Linux `org.freedesktop.FileManager1.ShowItems` over the session bus with `dbus-send`, or `gdbus` when that is not installed, falling back to opening the parent folder. Everything handed to the system (reveal, default app, links in the browser) starts on its own thread (`view::in_background`), the status bar says "Opening the file manager..." and shows a failure later; before, the UI thread waited for the launch (test `a_slow_system_program_never_holds_the_ui_up_and_its_error_still_shows`, a launch that takes 1 s: 1000 ms -> under 1 ms). The system dialogs already ran on their own thread; a start folder that does not answer within 0.5 s (a network drive that is gone) is now left out instead of holding the dialog back, and the status bar says that the dialog is opening.
- "Hide files hidden by the OS" (Windows only, default on) drops entries with the hidden or system attribute from the tree; the attribute comes from the directory listing (`DirEntry::metadata` on Windows needs no extra call), so the tree and the index read no more than before. The index skips those entries always, as it skips dot files; on Linux the check is compiled out. The flag is part of the tree cache's config hash, so switching it reloads the tree.
- Collapse all in "Show only this folder" closes the folders under the shown one and keeps a copy of the whole tree's expansion; leaving the view merges it back, and the session saves the merged set.
- "Show only this folder" works on workspace roots too, and on several folders at once: Ctrl+click folders to pick them (they get the selection colour; a plain click still opens or closes a folder), then "Show only these N folders" in the menu of a picked one. The header lists each shown folder with its own breadcrumb and an X ("Stop showing this folder"); with one folder the X and Esc show the whole tree as before. `TreeModel` keeps the shown folders as a list (`focuses`, `set_focuses`, `add_focus`, `remove_focus`; `focus()` is the first one); a folder inside one already shown is ignored and a parent replaces its shown children. The session saves the first one in `focus` and the rest in `focus_more` (absent in old sessions).
- More file trees ([adr], "View instances"): dragging the Files panel (its icon or its tab) out of a sidebar into the main area, a split or out of the app, "Open another file tree in a new window" in its tab menu, or "Open another file tree" (palette `view.another_tree`, the Files tab's or icon's menu: a split below the tree it came from) opens "File tree 2", 3, ... and leaves the first tree where it is; the copy starts with the source's open and shown folders. Dragging Files between the sidebars and the "Move to ..." items still move it. "Reveal active note in file tree" and "Show only the active note's folder in the file tree" (palette `file.show_only_folder`, `Command::ShowOnlyFolder`) go to the tree last clicked in (`Trees::recent`, `trees::take_command`); so does keyboard focus (`FocusSidebar`). Kittests `tree_instances::*`, `panel_windows::the_files_panel_dragged_out_opens_a_second_tree_with_its_own_focus`. Frame cost (perf profile, `dock_perf::file_tree_frame_with_one_and_two_tree_instances`, 2000 open rows per tree, median of 300 frames, two runs): one tree idle 0.21 / 0.21 ms, hover 0.25 / 0.25 ms; a second tree below it in the sidebar idle 0.19 / 0.24 ms, hover 0.21 / 0.22 ms; the second tree full height in the main area idle 0.23 ms, hover 0.24 ms: only the rows in view are laid out, so a second tree adds what its visible rows cost and nothing per open row. Each tree is its own `TreeModel` with its own expansion, shown folders, scroll and picked folders (`crates/ui-egui/src/sidebar/trees.rs`); it is drawn by swapping it with `state.tree` for the frame. Extra trees follow the main tree's roots, filters, sort and folder notes every frame (`TreeModel::follow`) and its folder reloads (`record_changes` logs `invalidate`/`invalidate_all` of the main tree only while extra trees are open). Their expansion and shown folders are saved with the dock layout (`DockLayout::trees`); closing a tree's window drops that tree.
- Delete on a focused tree row sends the same `Trash` command as the menu (confirmation, trash thread). A clicked row now takes the keyboard focus.
- Selection (`FilesPanel::marked`, now files and folders as `TreeEntry`, plus an anchor): Ctrl+click toggles (`tree_select::Marks`, a list plus a set of its paths), Shift+click and Shift+Up/Down take the shown rows between anchor and target (`tree_select::range`, no roots, no skeletons); actions use `Marks::picked` (nothing inside a selected folder twice). Delete and the menu send one `TrashMany` (one confirmation, then one `TrashConfirmed` per item); a drag of a selected row moves every item with one `Move` each; Ctrl+C keeps the paths in `EguiUi::tree_clip` (shared by every tree window) and on the clipboard as text, Ctrl+V sends `CopyInto` (background copy). A name that is taken, in a drop, a paste or a move inside the tree, asks "Keep both", "Replace", "Rename" or "Cancel" (folders: no "Replace"), once for all names of one drop, with "Decide for each one" and "Always use this option" (setting "Dropped or pasted name already exists", `name_conflict`); [adr], tests `command::clash::tests::*`, kittest `tree_os_drop::a_taken_name_dropped_on_the_tree_asks_and_the_choice_is_carried_out` (screenshots `tree_drop_name_taken`, `tree_drop_name_taken_rename`, `tree_paste_names_taken`). Ctrl+C / Ctrl+V are read from egui's `Copy` / `Paste` events (what eframe sends for those keys) or the plain key presses.
- Empty folders: `TreeRow::empty` is set while the rows are built (only when they change) for a closed folder whose cached listing has nothing shown in it; no folder is read for it (`collapsed subdirs must NEVER be read` still holds). Painting it is a stroked instead of a filled chevron.
- Free space: the scroll area is three row pitches taller than the rows. Tree idle frame (perf profile, `uxperf_file_tree_nested_idle_frame`, 180 rows, 3 runs each): before median 0.18 ms, p90 0.18-0.19 ms; after median 0.18 ms, p90 0.18-0.19 ms. Tests: `tree::tests::a_closed_folder_is_empty_only_when_its_listing_is_known_and_empty`, `tree_select::tests::*`, `command::tests::trash_many_asks_once_for_all`, kittest `tree_select::*` (screenshots `tree_select_marked`, `tree_select_range`, `tree_select_drag`, `tree_select_menu_paste`, `tree_select_trash_confirm`, `tree_empty_folder`, `tree_free_space`).
- Rows in view stay where they are when rows appear or go above them (`files.rs`, `follow_rows`: the rows in view are looked up again whenever the rows change, by depth and path, and the view follows the topmost one that did not move or that moved together with another, so a folder opened in view, a file saved or synced in a list sorted by date, or the other copy of a folder shown under two roots does not carry it away). Reveal, the arrow keys, Page Up / Down and End count the gap between rows in every long list (tree, outline, links, git panel, branches, stashes, file history, history, folder browser, command palette; `outline::reveal`); before, a revealed note 500 rows down was about 100 rows away. Kittests `lists_big::*`, `git_v2` and `history::the_end_key_*`; the branch, stash and file history pickers have no test of their own.
- "Folder indent (px)" (4-40, default 14) is read every frame; nothing is cached by it.

Nothing on the frame path changed beyond one config read per frame, so no timing was taken. Tests: `tree::tests::collapse_all_in_focus_closes_only_the_shown_folders_and_leaving_restores`, `tree::tests::os_hidden_means_the_hidden_or_system_attribute`, `command::tests::file_uri_percent_encodes_everything_but_path_characters`, kittest `tree_menu::*` (screenshots `tree_delete_key`, `tree_focus_collapsed`, `tree_indent_32`).

#### Large selections in the file tree

17,014 notes in two folders, 5,000 of them in one folder; `cargo test -p iron-sheets --profile perf --test perf -- big_tree --nocapture --test-threads 1`; five interleaved runs, load below 1, notes in a RAM-backed folder; median (range) of the longest frame in ms:

|with marked files|before|after|
|-|-|-|
|start to drag 1,000|342 (340-343)|0.3 (0.3-0.3)|
|start to drag 4,900|8,047 (7,835-8,124)|0.3 (0.3-0.3)|
|Delete key, 1,000|346 (342-348)|1.3 (1.2-1.4)|
|1,000 go to the trash after the question|215 (213-216)|33 (33-34)|
|move 1,000 to another folder|368 (365-371)|106 (104-107)|
|a file appears outside, 1,000 marked|32 (31-32)|3.6 (3.2-5.7)|
|a file appears outside, 4,900 marked|612 (571-620)|5.2 (4.9-5.9)|
|every frame, 4,900 marked (median frame)|7.1 (7.1-7.1)|0.27 (0.26-0.27)|

The marks are a list with a set of its paths (`tree_select::Marks`), and a group move reveals only its last item.

Then the file work itself was cut up, same test, five interleaved runs, load below 2, median (range) in ms:

|1,000 files|longest frame before|after|all done before|after|
|-|-|-|-|-|
|move to another folder|106 (104-112)|15 (14-18)|131 (128-137)|89 (83-92)|
|to the trash|35 (33-41)|9 (7-11)|50 (46-54)|157 (152-194)|

A group move renames for at most 8 ms per frame (`move_some`); most of the old frame was not the renames but a copy of the whole list per file. The trash has one thread per batch instead of one per file (`start_trash`), so all files take longer and no frame does. Tests: `sidebar::moves::group_tests::*`.

### Quick search (Ctrl+Alt+O)

"Quick search..." (`file.search_all`, formerly "Search file names and contents", Ctrl+Alt+O, rebindable) opens the palette in `PaletteMode::Search`. The query goes to two sources that already exist: the quick-open ranker (same candidates, worker above 2 000 files, no "Create note" row; a file or folder row stays only when every query word is a substring of its folded path, so a path that merely holds the letters in order never outranks a content hit) and the workspace search (`SearchModel` from the search sidebar, its own instance: literal, case-insensitive, 150 ms debounce, deferred until the first scan has a searchable list, unsaved text of open notes searched instead of the file, errors shown). Rows: file-name matches first, then one row per hit (`Name.md:<line>`, the trimmed line with the hit underlined and cut to start a few characters before a hit that sits far right, the folder as hint); a stream of hits keeps the selected hit selected, and a rebuilt name list keeps the selected row; a changed query drops the old hits at once, so an Enter before the new hits arrive waits instead of opening a stale one. Enter runs `OpenHit` (caret on the hit, the search-pulse mark); while the list is empty and hits are still due, Enter waits for them. The status line above the list is the search sidebar's text ("...", "indexing workspace...", "N hits in M files, searching...", "No results for ...", the error). The palette's content search stops at 500 hits ("(limit of 500 reached)"); closing the palette drops the job. Tests: `palette_model::tests::search_mode_*`, `a_word_only_inside_a_note_is_preselected_and_enter_opens_the_line`, `a_hit_far_into_a_long_line_is_shown_with_its_match`, `selection_stays_on_its_hit_while_more_hits_stream_in`, kittest `panels::search_all_finds_a_word_inside_a_note_and_opens_it_at_the_line` (screenshots `search_all_content_hit`, `search_all_opened`).

Cost, perf profile, 5 000 notes in 50 folders, queries "t" ... "topic 42" typed one by one (`cargo test -p iron-sheets-app-core --profile perf --lib -- --ignored search_mode_keystroke --nocapture --test-threads 1`): the refresh on the keystroke frame takes 0.005-0.07 ms (quick open on the same notes: 0.001-0.05 ms); hits are all in 152-161 ms after the keystroke (150 ms of it debounce); the most expensive refresh while hits arrive 0.28-0.71 ms (500 hit rows). Search sidebar change found on the way: a new file group was inserted in sorted position and every later group index shifted in the path map, quadratic in files with hits; with 5 000 hits in 5 000 files one poll on the UI thread took 19-41 ms. Groups are now appended and sorted once per poll (same order, `rows_never_reorder_while_streaming` still passes): 3.7-6.1 ms for that poll with 5 000 hit rows, measured through the palette without its 500 cap.

### Hidden folders, folder search and quick open matching

- Settings > Files has two pattern lists with the same glob syntax: "Exclude patterns" (`exclude_globs`, as before: not walked by the tree, the index, the watcher or git discovery) and "Hidden folders" (`tree_hide_globs`, new, default empty). The tree filters with both lists (one `ExcludeSet`, its signature in the tree cache's config hash); the index and the watcher only with the excludes, so a hidden folder's files stay indexed and `[[links]]` / `![[embeds]]` into them resolve. Quick open drops notes and folders below a hidden folder (`ExcludeSet::matches_within`, every leading path component). Changing "Hidden folders" reloads the tree only; the index is not rebuilt. The tree menu has "Hide folder" (hidden list) and "Exclude folder" (exclude list). Old configs load unchanged: patterns an older "Hide folder" wrote into the exclude list stay excludes.
- "Folder notes" (Settings > Files, default on) already switched every folder-note special case off: tree rows (underline, accessibility description, click opens, hidden note row, reveal of the note selects the folder) all go through `TreeModel::folder_note_of`, which returns nothing when it is off; links and the index have no folder-note handling. A kittest covers the off state.
- Quick open lists folders behind "Search folders" (`quick_open_folders`, default on): the folder candidates are the ancestors of every indexed file, built with the note candidates when the index generation or the hidden list changes. Enter on a folder runs `RevealInTree`: Files view, folder expanded, row selected and focused (leaving "Show only this folder" if the folder is outside it); a folder note (`Name/Name.md` or `.typ`) opens as well.
- Why notes were not found, each with a test that failed before (`palette_model::tests::*`):
  - Names stored decomposed (NFD, as macOS writes them) never matched a composed query: the fuzzy matcher compared code points. `fuzzy::fold` now folds a Latin, Greek or Cyrillic letter with diacritics to its base letter and the query drops combining marks, so `über`, `uber` and `U\u{308}ber` match each other (`decomposed_names_match_composed_queries_and_back`).
  - Words had to appear in query order and `-` had to match a literal `-`: the query was one subsequence with spaces removed. In quick open's file search several words (split at spaces, `-`, `_`) now match independently in any order and their scores add up (`fuzzy_rank_words`; `words_match_in_any_order_and_dashes_match_spaces`). The command palette, tags and wiki-link completion keep the in-order match (`fuzzy_rank`, `fuzzy_match`); they get the accent folding.
  - An exact name deep in the tree was dropped from the 100 results: the score subtracts a quarter of the path length, so 150 `Plan MM-DD.md` at the root outranked `Clients/.../plan.md`. A name bonus now orders the results: name equals the query, name starts with it, name contains every word, then path-only matches (`fuzzy_rank_bonus`; `an_exact_name_deep_in_the_tree_is_not_crowded_out`).
  - Paths longer than 512 characters were matched on their first 512 only, so the file name was never reached. The matcher now keeps the first folder (up to 64 characters, so a root name prefix stays) and the last characters up to 512 in all (`a_long_path_is_found_by_its_name`, `several_roots_and_a_long_path_keep_the_root_name`).
  - With several workspace folders the root folder's name was not part of the matched path, so `work plan` found nothing. Rows now show and match `<root name>/<path>` when the workspace has more than one root (`several_roots_can_be_told_apart_by_root_name`). "Create note" is not offered when the index already resolves the name, also when the note sits in a hidden folder (`no_create_row_for_a_name_that_exists_in_a_hidden_folder`).
  - Notes not indexed yet were already covered (tree-loaded notes, hint "not indexed"); the result cap was not a cause on its own (top-100 by score), only together with the length penalty above.
- Not fixed (symlinked folders and dot folders are not indexed, empty folders are not folder results, non-note files are not offered).
- Cost, release build, 50 000 notes in 500 folders with non-ASCII names, HEAD and this change as two test binaries run alternately three times on the same (loaded) machine (`cargo test -p iron-sheets-app-core --release palette_rebuild_time_at_50k quick_open_while_scanning -- --ignored --nocapture --test-threads 1`): candidate build 16.7-17.8 -> 24.9-26.2 ms with folder search (500 folder rows), 18.1-18.9 ms without; first query 27.3-28.9 -> 29.8-32.4 ms; keystrokes "no", "not", "note" 5.9-7.7 -> 7.9-10.3 ms; "note 1", "note 12", "note 123" 4.9-5.7 / 2.1-2.5 / 0.4-0.5 -> 7.6-7.9 / 5.5-5.9 / 1.5-1.6 ms (two words are two matches per candidate, and the word "1" alone keeps almost every candidate). Folding is a lookup table for U+0080-U+058F (built once). Above 2 000 files this now runs on a worker ("Quick open, outside changes and reloads off the UI thread").

### Restart

`Command::Restart` (palette `app.restart`, `crates/app-core/src/restart.rs`) resolves `std::env::current_exe()` (on Linux a program file replaced by a build reads `<path> (deleted)`; the path without that suffix is used when it exists), stores it with `std::env::args_os()` (without `--open-link <url>`, so a restart does not open that link again; with `--new-window` before any others, so its files are not handed to another window) and runs the normal Quit. `main` starts it after `eframe` has returned, so the session, config, locks and hand-off file of the old process are written and gone before the new one reads them; a quit cancelled at the unsaved-changes question drops the restart (`restart::poll`; it waits while the save picker of that question is open). The updater's "Restart now" uses the same path with no arguments. If `current_exe` fails or the file is gone the app stays open with a status-bar error; a spawn that fails after the window closed is printed to stderr (the window is gone by then). Tests: `restart_quits_then_starts_this_program_with_its_arguments`, `a_replaced_program_file_is_found_under_its_old_name`.

### iron-sheets links

`iron-sheets://open?root=<folder name>&path=<path inside it>[&line=<n>][#<heading>]`, modelled on Eclipse's workspace
resource links: the folder is found by name among the workspace folders (of several with that name, the one holding the
file), so a link works for anyone with the same folder layout. Parse, format and resolve live in
`iron_sheets_core::applink` (no GUI): every byte outside `A-Z a-z 0-9 - _ . ~` is percent-encoded, `/` separates the
path on every OS; refused in any segment: empty, `.`, `..`, `:` (drive letters, `C:x` relative joins and NTFS streams on
Windows), a trailing `.` or space, the Windows device names CON, PRN, AUX, NUL, COM0-9, LPT0-9 (any case, with any
extension), plus `\` and NUL anywhere; `resolve` also requires the joined path to start with the root and to be a file.
Unknown query keys are ignored, the scheme is case-insensitive. The place may come with or without `//` and with slashes around it (`iron-sheets:open?...`, `iron-sheets:///open/?...`); `join_ticket` reads a `join` link's percent-decoded `ticket=`. Every link the app makes (Copy iron-sheets link with and without a line, Copy link of a share) opens from the command line, from the link handoff to a running app, from a click in the preview and from Ctrl+click in the editor (kittest `every_link_the_app_makes_opens_from_the_command_line_the_preview_and_the_editor`, join links in the collab kittests). `crates/app-core/src/applink.rs` hooks into `command::execute` before the core
commands: `Command::OpenUrl` of such a link becomes `OpenPath` (line) or `OpenLink` (heading), `CopyAppLink` copies one
(caret line from the tab's cursor), `AppLinks(LinkJob::Register | Unregister | Check)` runs on its own thread, one
job at a time (Register, Windows: three
`reg add` under `HKCU\Software\Classes\iron-sheets` running `"exe" --open-link "%1"`, `CREATE_NO_WINDOW`; Linux:
`iron-sheets-links.desktop` with `Exec="exe" --open-link %u`,
`MimeType=x-scheme-handler/iron-sheets;` and `NoDisplay=true`, then `xdg-mime default`. Jobs use the program file under its name before a self-update (`restart::existing`). Unregister first checks and
removes only a registration that points at this program (another program's is an error; the button is enabled only
while the state is "this program"): `reg delete` of the
key; Linux removes the desktop file, the `mimeapps.list` default then points at a missing file and counts as not
registered. Every job ends with a check: `reg query ...\shell\open\command /ve` compared with the command this program
would write, or `xdg-mime query default x-scheme-handler/iron-sheets` plus the desktop file compared with the one this
program would write: `LinkState::Here`, `Elsewhere(command or desktop file)` or `Off` (a desktop file without a runnable `xdg-mime` is the
error "xdg-mime not found"); pure functions `linux_state`,
`windows_state`, `reg_query`, `reg_delete` are unit-tested). Register and Unregister report in the status bar; the
Settings row (`Kind::AppLinks`) shows both buttons and `applink::status_line`, and asks for a Check when it is first
shown with nothing known. `--open-link` as the first argument takes exactly one iron-sheets link and nothing else (no options, no
paths: a launcher that does not encode `"` cannot inject `--screenshot`, `--workspace` or folder arguments;
`iron_sheets_core::applink::link_argument`); a link given among ordinary arguments is opened after the workspace loads. Windows registration is
type-checked only.

### Preview clicks (2026-12-18)

A paragraph, table cell or diagram label with a link no longer covers its whole box with a click widget: egui gave that widget the click instead of the selection background, so a double-click on a word or a click to clear the selection did nothing anywhere in such a paragraph. The text box now only senses hover; a click that the selection background (or a stuck table header) receives over a link character follows that link, so a widget on top (a linked Mermaid node shape, the stuck header over hidden rows) keeps its click and a link fires once. Tests: `preview_c2::double_click_selects_and_click_clears_in_every_paragraph_and_input_timing` (press and release in separate frames, a 2 px jitter, both in one frame), `preview_c2::a_click_on_the_stuck_table_header_follows_only_its_own_link`, `mermaid_ux::a_click_on_a_linked_node_label_follows_the_link_once`. Frame cost on the 1 MB note in Preview (perf `preview_perf::preview_1mb_click_and_double_click_frames`, perf profile, median of 15): idle frame 0.21 ms, click press + release frames 0.41 ms, double-click 0.42 ms, clearing click 0.41 ms; the selection path does no relayout or text copy per click.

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

The editor half of a Split view knows it is shown beside the preview (`EditorState::beside_preview`, set by `editor_and_preview` like `passive`; the editor's own `tab.view` there is Source or Live): when the preview drives it, the editor re-applies `PaneScroll::follow` against its own line map while its layout settles (a re-wrap after a resize kept the top line's pixel offset and drifted 24 px off the preview's line before, 0 px now), the prefetch waits while a force is pending, and a caret jump in the same frame wins over the old follow (`keep_place` uses the follow only when the frame did not jump and clears it when it did). Test: `scroll_align::editor_follows_the_preview_line_while_its_layout_settles`. Perf profile, load average 4-11, base (main before these changes) run between two runs of the new build, medians in ms: `editor_1mb_split` wheel 0.49 (base) vs 0.50 / 3.71, key frame 0.83 vs 0.57 / 1.03, paste10k 3.32 vs 2.92 / 4.05, steady 2.59 vs 0.24 / 2.71 (bimodal from run to run before and after; the change is one bool per frame).

### Image sizes, resize handle and display-size decode

`iron_sheets_md::imgsize` parses the size: the last `|` part of a Markdown image's alt text or of a wiki embed's alias
(`300` or `300x200`, digits only), and `width` / `height` of `<img>` (px or a bare number, `width` also in percent of the column; `height`
alone keeps the aspect ratio); sizes are capped at 16384 px. The Typst preview engine and the Typst / PDF export use the
same sizes (`md-image` in the generated prelude, 1 px = 0.75 pt; one number keeps the aspect ratio, and an image wider than the column or higher than the page shrinks
as a whole; `md_feed::tests::sized_images_keep_their_shape_on_the_page` measures compiled pages). `ObjectKind::Image` and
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
`live::tests::image_resize_rewrites_quoted_listed_and_html_images`, `imgsize::tests::huge_sizes_are_clamped`.

### Change history

Persistent undo, the History sidebar tab (timeline, step diff, undo of an earlier step) and the file-change journal
([guide](guide.md#change-history)).

UI-thread cost: at each save the history is snapshotted as `Arc` clones of the newest groups (no text copied);
converting, encoding, hashing and writing the sidecar happen on the saver thread; loading and the SHA-256 check of the
note's text (`Doc::shared_text`, one copy per version when not already shared), prune and sidecar moves on the undo
worker; clear on its own thread; the step diff on its own thread; selective-undo planning on the change-history worker.

Measurements (2026-12-10, reference computer):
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

Per-person histories of a shared note (`collab`): every peer's update is applied with
its own yrs origin (`peer` + the sender's presence id; the host takes the id from the connection, a guest from the
update frame the host relays, wire version 7) and recorded in the note's `History` as a step with `Origin::Remote(id)`
(one peer's consecutive one-char updates join one step like typing); own edits and own Ctrl+Z (still the yrs undo
manager, own edits only) are recorded too, so the timeline of a shared note has every step with its author's name and a
"Changes by" filter. Undo this step is the selective undo above: the host may undo any step ("Undo <name>'s last
change" picks that person's newest), a guest only its own steps and the host's undo of one of its own steps (Take
back); a plan whose closure holds another person's step is refused for a guest. The host's undo of a guest's step goes
out as one `Reverted` frame (item, host id, the ids of every author whose step it undid (1-32), a 200-byte
description, the CRDT update) instead of a plain update, so every guest records exactly that update as one step marked
"undid <authors>" and each of those authors gets the notice; guests drop `Reverted` frames from guests at the host
(only the host sends them), the notice is limited to 10 a second per connection and its text is cleaned and capped. An
undo or Take back whose plan is overtaken by someone's edit (the note's version changed while the step was planned in
the background) is planned again for the same step, found by pointer, up to 20 times, instead of failing with "The
note changed meanwhile". A presence id, once claimed in a share, stays bound to the connection's authenticated
endpoint key for the share's life: another connection cannot take a guest's id while that guest is away (and so
cannot take its attribution or rename it in the stored history); the guest itself comes back under it because it dials
with one key per app run. Names reach every note of a share, also notes added or opened after the peer arrived. A
guest's copy never writes an undo sidecar, also after the share ended or when the guest shares the copy itself. The sidecar format is version 3 (`peer` and `undid` per step, the names of the authors); versions
1 and 2 still load. Cost on the receiving side (release `collab_perf`, three runs each, applying a peer's 1-char
update including the history step): 100 KB note 31.9 µs before, 31.7-32.0 µs after; 5 MB note 104 µs before,
99-107 µs after (noise); own keystroke in a shared note 3.87 / 51.6 µs before, 3.87-3.92 / 52.1-52.6 µs after (100 KB /
5 MB). Memory: the history now holds a shared note's steps (after 4 000 own edits on a 100 KB
note: 24.6x the text instead of 17.7x; 5 MB: 2.45x instead of 2.31x). Tests: `collab::tests::{every_peers_edits_are_steps_of_their_own_with_its_name,
the_host_undoes_a_guests_older_step_and_the_guest_takes_it_back, take_back_after_someone_else_edited_the_same_place_is_refused,
a_guest_undoes_its_own_older_step_but_never_anothers}`, `collab::session::tests::the_host_undoes_a_guests_change_the_guest_is_told_and_takes_it_back`
(also a forged `Reverted` from a guest is dropped), `collab::wire::tests::updates_name_their_author_and_undo_notices_round_trip_cleaned`,
`undo_store::tests::a_sidecar_of_format_2_still_loads_and_format_3_keeps_peers`,
`change_history::tests::{steps_name_their_author_and_whose_change_was_undone,
an_undo_still_lands_when_a_peers_edit_arrives_while_it_is_planned, an_undo_that_also_reverts_a_later_step_names_every_author}`,
`collab::tests::a_former_guests_copy_never_writes_history_even_after_the_session_ends`,
`collab::session::tests::{notes_added_after_a_peer_arrived_still_know_its_name, a_left_guests_id_stays_reserved_for_that_guest}`,
`collab::net::tests` (the host learns the guest's iroh key), kittest
`collab::the_host_undoes_a_guests_change_and_the_guest_takes_it_back` (screenshots `collab_history_host_names_the_author`,
`collab_history_host_undid_bob`, `collab_guest_told_with_take_back`, `collab_history_guest_took_back`).

Tests: `editor::model_tests::{selective_undo_of_independent_steps_in_any_order,
overlapping_later_steps_are_a_conflict_and_join_the_closure, selective_undo_matches_a_tombstone_model_for_random_scripts,
doc_selective_undo_is_one_recorded_step, reconstruct_gives_the_text_around_a_step,
export_and_import_round_trip_through_postcard_and_respect_limits}`, `undo_store::tests::*`,
`docs::tests::undo_history_survives_a_new_store_unless_the_file_changed_outside`, `change_history::tests::*`, UI
`it/history.rs` (screenshots `history_timeline`, `history_step_diff`, `history_conflict_dialog`,
`history_after_restart`, `history_files`).

### Line spacing, mode-switch scroll, find in selection (ux3)

Line spacing (Settings > Editor: "Line spacing", "Heading line spacing", "List line spacing", each 0.5-3, default 1) sets `TextFormat::line_height` on the laid-out sections of each editor unit (`Sections::line_factor`, `theme::stretch_rows`) and of each preview paragraph and heading (`TextOpts::line`); the unstretched path is untouched at 1.0 (`stretch_rows` returns at once), so the default look and the default cost are the same as before. Off-screen editor units are estimated from the same stretched metrics, so the scroll maps and the content height stay right. A change bumps the theme generation, which re-lays the editor out once.

Typing cost (perf profile, `cargo test -p iron-sheets --profile perf --test perf -- editor_line_spacing_typing editor_100k_lines_typing_end --nocapture --test-threads 1`, medians of 40 keystrokes, key frame / next frame):

| note, caret | before (main, no spacing code) | after, spacing 1 | after, spacing 1.5 |
|-|-|-|-|
| 2,000 lines, middle | 0.71 / 0.38 ms | 0.37 / 0.28 ms | 0.34 / 0.25 ms |
| 100,000 lines, end | 0.80 / 0.34 ms (second run 0.64 / 0.35) | 0.43 / 0.28 ms (second run 0.61 / 0.30) | 0.43 / 0.25 ms |

The differences are run-to-run noise (same machine, one run each); the spacing adds no measurable cost on the keystroke path.

Follow-up (line-spacing batch): the editor takes the line kind from the Markdown highlighter's tokens of the line (`md_line_kind`), so lines inside code blocks keep the body spacing like in the preview; the factor is hashed into the unit cache key (`big_key`), and with heading and list spacing at 1 it returns at once without a token lookup. A spacing change from Settings keeps the top line of the editor and the preview (`keep_top_lines`, as for a font zoom). Typing cost, same command with `[line, heading, list]` spacing, key frame / next frame medians, before (no token lookup) / after, one run each while other builds ran:

| note, caret, spacing | before | after |
|-|-|-|
| 2,000 lines, middle, [1, 1, 1] | 0.81 / 0.42 ms | 0.83 / 0.39 ms |
| 100,000 lines, end, [1, 1, 1] | 0.93 / 0.42 ms | 1.01 / 0.49 ms |
| 2,000 lines, middle, [1.5, 1, 1] | 0.69 / 0.29 ms | 0.85 / 0.40 ms |
| 100,000 lines, end, [1.5, 1, 1] | 0.81 / 0.35 ms | 0.82 / 0.33 ms |
| 2,000 lines, middle, [1.5, 1.5, 1.5] | 0.67 / 0.32 ms | 0.67 / 0.30 ms |
| 100,000 lines, end, [1.5, 1.5, 1.5] | 0.80 / 0.31 ms | 0.80 / 0.32 ms |

The differences are noise (the paths at [1, 1, 1] and [1.5, 1, 1] run the same code before and after); the token lookup at [1.5, 1.5, 1.5] costs nothing measurable.

Switching between a writing mode (Source, Live) and Preview stores the source line at the top of the pane that was shown (`PaneScroll::restore`); the other pane scrolls to it and holds it while its line map settles (`hold_restored_line`: a new force only when the target y moves), until the user scrolls, clicks or types. Leaving Split keeps the preview's top line for Preview and Live and the editor's for Source; entering Split keeps the shown pane's top line; with sync scroll on the other pane goes to the same line, with sync scroll off it returns to its own top line from when Split was last left (`Tab::split_lines`, reset when the tab shows another note); a line still pending from an earlier switch (its pane has not been laid out with it yet) is passed on instead of the pane's stale offset, so quick switches never fall back to the top; the Typst preview (PDF viewer and its own page view) holds a restored line like the Markdown preview (`view_switch::a_typst_note_keeps_the_top_line_between_source_and_preview`), and a page key there ends the hold (input read before the viewer consumes it; `a_page_key_in_the_typst_preview_ends_the_held_line`); a Split that showed only one pane (narrower than `SPLIT_MIN_WIDTH`, or two editor or two preview halves) reads only that pane's line (`Tab::split_shown`, set each frame by `tab_ui::split`; `leaving_a_narrow_split_keeps_the_editor_line`), and a shown pane without a line still lets the other pane return to its own one (`view_switch::every_view_switch_keeps_the_top_line_with_sync_scroll` / `_without_sync_scroll`: all twelve switches between Source, Live, Preview and Split from the middle of a long note, each pane within one line).

Find in selection keeps the scope as a byte range plus the document version and maps it through `Doc::changes_since` on every frame of the find bar (start sticks before, end after inserted text), so the range follows edits; the worker filters matches to it (part of the search key). The editor tints the scope's rows with a faint selection-coloured band (`FindBar::paint_units`, test `ux3::the_find_scope_is_tinted_in_the_editor`). The scope is a source range, so it belongs to the editor's find bar: the preview's find searches the rendered text and clears it. A one-line selection taken into the query is remembered (`FindModel::taken`): toggling "Regular expression" escapes it or puts the plain text back, as long as the query was not edited since (`a_taken_selection_follows_the_regex_toggle_both_ways`).

Heading and list spacing are a gap above the first row of the heading or list item, not a taller line: the editor stretches every row by the general line spacing only and sets `LayoutJob::first_row_min_height` to the first row's height times heading or list spacing (`theme::first_row_height`); the preview does the same for its paragraphs and headings (`TextOpts::first`), so a wrapped item gets one gap, not every row stretched (`spacing::spacing_is_a_gap_above_a_wrapped_item_not_a_taller_row`). A Setext heading (`Title` over `===` or `---`) has its title line marked as a heading by the Markdown highlighter (one line of look-ahead, `Hl::setext_level`), so it gets heading spacing in the editor like in the preview (`a_setext_title_gets_heading_spacing_in_the_editor`). Notes over the highlight limit (BigSource path) take the line kind from the window highlighter's tokens of the line, so they get heading and list spacing too (`big_notes_get_heading_and_list_spacing`). Perf profile, load average 4-11, base (main before these changes) run between two runs of the new build, medians in ms: `editor_line_spacing_typing`, key frame: [1, 1, 1] 2,000 lines 0.45 (base) vs 0.53 / 0.69, 100,000 lines 0.49 vs 0.57 / 1.01; [1.5, 1, 1] 0.34 vs 0.44 / 0.87, 1.06 vs 0.35 / 1.12; [1.5, 1.5, 1.5] 0.65 vs 0.35 / 0.82, 0.80 vs 0.39 / 1.04. The second new run ran under rising load (its next frames are 1.5x the first's too); no direction across runs. `math_note_typing_in_a_formula` (block syntax memo, hold guard) Source 0.76 vs 0.80 / 0.96, Live 0.74 vs 0.75 / 0.98; `editor_1mb_typing_with_find_open` (scope band) re-run twice alternating: 1.96 / 2.01 (base) vs 1.93 / 1.98.


### Bug batch 2026-12-16: fullscreen settle, aux window cost, caret width, nested fences, Typst main file

F11 flicker (B6): after a window resize the Split preview jumped by about a section every few frames for 22 frames, because a preview that started following the editor before the editor's scroll map existed (a tab opened at a line, a restored session) kept `Follow::Fraction` for good, and a fraction of a content height that settles over 20 frames moves the visible text. `scrollsync::sync` now turns a fraction follow into a line follow as soon as both maps exist (unit test `a_fraction_follow_from_before_the_maps_becomes_a_line_follow`). Kittest `fullscreen::fullscreen_resize_settles_in_a_few_frames` (300-section note, 1100x720 -> 1600x1000, frames that change more than 1000 px): before, changes in frames 1, 2, 6, 8, 14, 16, 18-22 (about 67 000 px each); after, frame 1 only, with and without a wheel scroll first. Frame time during the settle is unchanged (3.6-6 ms in the debug test build, the preview lays out the new width).

Auxiliary windows (B7), perf `aux_perf::settings_window_cost_per_main_frame` and `settings_sections_cost_and_idle_repaints` (perf profile, main frame medians; "native" drives the Settings viewport the way eframe does: its pass runs only when a frame asks for it). Before (main 306fdaa, Settings an immediate viewport): Settings closed idle 0.18 ms, pointer move 0.19 ms, keystroke 0.36 ms; native Settings open idle 0.41 ms, pointer move 0.41 ms, keystroke 0.55 ms, 1.00 Settings passes per main frame (on a real window also painted and swapped inside the main frame). After (Settings a deferred viewport that borrows the state it edits between main frames): native Settings open idle 0.19 ms, pointer move 0.19 ms, keystroke 0.33 ms, 0.00 Settings passes per main frame (none per keystroke or idle frame; kittest `settings_window::the_separate_window_repaints_for_main_changes_and_not_for_typing`); a Settings pass on its own input 0.27 ms, outside the main frame. Embedded Settings (no native viewports) stays a window inside the main frame: idle 0.41 ms; by page General 0.41, Appearance 0.52-0.64, Editor 0.43, Preview 0.38, Toolbars 0.35, Files 0.40, Typst 0.29, Extensions 0.45, Keyboard 0.32 ms. Viewer windows, perf `aux_perf::viewer_and_tab_windows_cost_per_main_frame` (same setup; a note with an image and a Mermaid diagram in split view, the window opened from the preview). Before (main bcb3cb3, immediate viewports): closed idle 0.17 ms, pointer move 0.17 ms, keystroke 0.34 ms; image window open idle 0.20, pointer move 0.20, keystroke 0.32 ms; diagram window open idle 0.20, pointer move 0.20, keystroke 0.32 ms; 1.00 window passes per main frame each (on a real window also painted and swapped inside the main frame). After (deferred viewports that own their state): image idle 0.18, pointer move 0.18, keystroke 0.31 ms (0.21/0.21/0.31 in a rerun while another build ran); diagram idle 0.18, pointer move 0.18, keystroke 0.31 ms; 0.00 window passes per main frame (one placement pass after opening; the test asserts none per keystroke); panning and zooming an image and selecting diagram text run no main frame (kittest `viewer_window::*`). Tab windows (a second note dragged into its own window, same test, kind "tab"). Before (main f82633a, immediate viewport): idle 0.24, pointer move 0.24, keystroke 0.38 ms, 1.00 window passes per main frame (closed in the same run 0.18 ms idle); on a real window also painted and swapped inside every main frame. After (deferred viewport that runs on the whole app between main frames): idle 0.19, pointer move 0.20, keystroke 0.32 ms (closed in the same run 0.21 / 0.18 / 0.40 ms; another build ran meanwhile, an earlier run gave 0.22 / 0.23 / 0.38), 0.02 / 0.01 / 0.02 window passes per main frame (only after worker results; the test asserts fewer than 50 per 200 keystrokes), a window pass 0.06-0.07 ms, outside the main frame; debug profile: closed idle 0.42 ms, tab window idle 0.43 ms. A caret blink or pointer move in the main window runs no window pass, and pointer moves in the window run no main frame (kittest `tab_window::*`).

Caret (B9): the editor caret (and extra carets of a multi-selection) is a filled rectangle `floor(1.5 * pixels_per_point)` physical pixels wide (at least 1), snapped to whole pixels, and moved right to stay inside the text area at column 0 (`caret::bar`). Before: a 2-point anti-aliased line, 2 px at 100 %, 4 partly covered columns at 125 %, 3 at 150 %, and at column 0 with wrapping off half of it was clipped (1 px at 100 %, 2 at 150 %). Kittest `caret_width::caret_has_one_crisp_width_at_column_zero_and_mid_line` checks the pixel width at column 0 and mid-line at 100 %, 125 % and 150 %, with and without line numbers and wrapping.

Tab / Shift+Tab on a numbered list item renumbers the lists it changes (`md::edit::on_tab_width`, `renumber_op`): the moved item starts a sub-list at 1 or continues the one it joins, items that continue a list follow it, items that became the start of a list are numbered from 1, and every other list keeps its own numbers; fenced and indented code inside items is skipped. Only the list block around the edit is copied and walked, never the whole note: `bench_tab_on_a_numbered_item_in_a_big_note` (release, 3 MB note of 100 000 lines below a 3-item list, median of 20) 912 µs (max 2.2 ms) when the whole note was copied twice, 0.7 µs (max 15-18 µs) block-only (2 runs).

Fenced code inside list items and quotes/callouts (B10) is coloured in the source view: the code highlighter gets the body with the list indent (up to the opener's indent) and the `>` markers of the opener's prefix stripped, and the runs are mapped back per line; `>` keeps the quote colour (`codehl::fenced`, `md::highlight::fence_info`; tests `fences_in_lists_and_quotes_highlight_without_their_prefix`, `fences_in_lists_and_callouts_are_code`, kittest `codehl::fences_in_lists_and_callouts_are_coloured_in_the_source_view`). Only fences with a prefix copy their body (one `String` per fence and highlight call); not measured separately.

Typst main file (B11): opening a `.typ` file that a workspace `.typ` file includes or imports (directly or through other files; `#include "..."`, `#import "...": ...`, paths relative to the including file or to its root with a leading `/`) previews and compiles that top file, with the unsaved text of every open file it reads in place of the file on disk (`Engine::set_document_files`); every file it reads has its own scroll anchors (`DocSnapshot::files`), `anchors` and `Diagnostic::file == None` mean the main file, and the error list names a file only when it is not the open one. The search reads the workspace's `.typ` files from the index on a background thread when the preview tab is created (`core::typst_main::find_main_in`); until it answers the preview shows its page placeholder. Tests: `typst_main::*` (core), `engine::a_document_reads_open_buffers_and_reports_lines_and_errors_per_file`, kittest `typst_main::an_included_file_previews_its_main_with_the_unsaved_buffer`.

### Remote embeds and HTML files

`<iframe>`, `<video>`, `<audio>`, `<embed>`, `<object>` HTML blocks with an http(s) source are a placeholder in their
final size with a Load button; nothing is fetched when a note opens (`remote_html::remote_embeds_show_a_placeholder_and_load_nothing_until_clicked`).
Without `webview` the button says "Open in browser". It asks first outside trusted folders or workspaces. With `webview` on Windows the page then shows in its box in the
preview: `Command::ShowRemote` records the allowed (note, address) pair for the session, the preview hands each visible box to
`webtab_win` (`Inline::show`), and after the frame one WebView2 child window per box is moved there. The child window
covers only the visible part and the page inside is shifted, so a half scrolled page is cut at the pane edge without a
new page layout. Pages are keyed by tab, note, address and occurrence, so edits elsewhere in the note do not reload them; at most
8 stay alive. They hide under menus and dialogs, cannot download or autoplay, and hand the mouse wheel to the note when
they cannot scroll further. YouTube refuses players without a `Referer` (its error 153), so its players run in an iframe of a small page of the app (`embed://localhost`), which gives them an origin. A page inside an embedded note always needs the click. Without `webview` the page opens in the system browser. `.html` files open as source with a read-only preview of `html_file_to_markdown` (no scripts, styles, `<head>`),
converted on a background thread 150 ms after the last edit.

On Linux with `webview` the same boxes are painted from the helper process of browser tabs, one per page, started with
`--embed` (`webtab::Inline`, `webview::run_embeds` after each frame, `webview::MAX_EMBEDS` = 8 as a hard limit: a ninth box
in view says so and offers the system browser). The helper's frames become a texture at the box, one texel per screen
pixel, cut at the pane edge; pointer, keys, text, select menus and the context menu work as in a browser tab, Escape gives
the keyboard back, and the wheel always goes to the note (Windows lets the page scroll first). With `--embed` the helper
allows no download, no autoplay with sound and no window of its own (a page that cannot be painted ends), and reports a
new window to the app, which opens a browser tab. YouTube players run in the same small page as on Windows, loaded with
the base address `http://embed.localhost/`, meant to reach YouTube as the `Referer`; nothing is requested from that address. A
page out of view gets no answer to its last frame, so it sends none and causes no repaint; its title, address and loading
messages are dropped. The process ends with the tab, the address in the note's text, the "Browser tabs" switch, or
the app; a crashed or missing helper shows the reason (tooltip), Retry and "Open in system browser". Before this change a
helper outlived its closed browser tab until the app ended (its input pipe stayed open); fixed for both.
Tests: `crates/app/tests/webview.rs` with a fake helper. With the real engine (WebKitGTK 2.54, Wayland and X11): `IRON_SHEETS_WEBVIEW_LIVE_EMBED=<address> cargo test -p iron-sheets --features webview --test webview`, with `IRON_SHEETS_WEBVIEW` naming a script that starts `iron-sheets --webview-helper`; it saves pictures and prints the state. A local page draws, takes clicks, opens a new window as a browser tab; sound and windows without a click are refused. YouTube's player loads without error 153 but stayed black on a system without GStreamer codecs; playing is not checked.

Measured 2026-12-31 on WSL (Arch), test profile, fake helper, a 560 x 315 box above 200 paragraphs, CPU time of a frame
(median of 400, range of three runs): no page 0.73-0.75 ms, still page 0.72-0.73 ms, a page that changes completely in every
frame 1.23-1.44 ms. Repaints in 0.5 s: 0 for a page scrolled away or behind another tab, 0 in 0.3 s for a still page in view.

Measured 2026-12-17, `--profile perf` (a throwaway test, shared machine): a 1 MB generated page (headings, paragraphs,
links, lists, tables) converts in 61 ms to 659 KB of Markdown, which the preview's parse worker then parses in 49 ms
(29 620 blocks); both off the UI thread. The placeholder adds one tag scan per HTML block to layout and height
estimates (first tag only).

### Preview HTML: tables, details, align (2026-12-20)

HTML `<table>`s read `colspan` (capped at 64, and stopped before a column a rowspan still covers), `rowspan`
(clamped to the rows left, 1 in the header row), `<caption>` (a centred paragraph above
the table) and `<thead>`/`<th>`: the first row is the header only when it sits in `<thead>` or holds only `<th>`
cells, else the table has no header row; a table over 256 columns or 100 000 cells, or one without rows, stays raw
HTML (`BlockKind::Table::header` empty, laid out at height 0); `<th>` cells in
body rows are bold. Spans are `BlockKind::Table::spans` (`CellSpan`, row 0 = header slot); covered cells stay in the
grid as empty cells, so caret, find and selection keep their per-cell indexing; a table with spans paints one outline
per cell instead of full grid lines (only cells that meet the clip rect); covered cells and the missing header row
take no clicks, and a header-less table copies without an empty first line; Typst export writes `table.cell(colspan:, rowspan:)` and skips covered cells.
`<details>` is `AlertKind::Details`: foldable like a callout, but no tinted box or bar, title in text colour,
exported to Typst as a plain `#block` with the bold summary. `align` now aligns every row of a wrapped paragraph or
heading (`align_rows` in `layout.rs` moves the galley rows and kbd boxes after layout, pixel-snapped; the galley rect
widens to the column, so caret, hit tests and selection use the moved rows), and code blocks, tables and display
formulas move as one box (a formula without `align` stays centred; `math_min` no longer centres on its own). HTML list
items on one source line get list spacing (`gap_at`) and carry their source column (`Block::col`, from the HTML
block's first-line column plus the column inside the block), so the preview caret lands in the right item
(`chunk_src`). Typst export also writes text colour (`text.with(fill: rgb(..))`), `<small>` (`size: 0.8em`), block
`align` (`#align(center|right)[..]`) and an `<abbr>` title in parentheses after its first use. HTML containers deeper
than 32 are flattened into the 32nd (`MAX_DEPTH` in `parse.rs`), so 4000 unclosed nested `<ol><li>` cost 8 002 000
container entries before and at most 32 per block now. A top-level Markdown heading forgets unaligned HTML block tags
left open before it (`HtmlState::forget_plain`), so the section cache and the full parse align misnested later closes
the same way. Image file tabs keep zoom and pan in the session (`TabState::image`, `ImageView`), not in egui memory.

Measured 2026-12-20, `preview_perf::preview_html_heavy_note` (perf profile, Preview, 1 MB of headings, centred
paragraphs, details, one-line lists, tables with caption and spans, right-aligned code; another agent building at the
same time): md parse median of 5 31.4 ms before / 38.2 ms after (before, every table with a `<caption>` fell back to
one raw HTML block, so the after parse does more; it runs on the parse worker); full layout 217 frames / 555 ms
before, 123 frames / 318 ms after; steady frame med 0.18 / 0.18 ms; wheel med 0.29 / 0.30 ms (p90 0.56 / 0.36);
edit frame med 0.91 / 0.53 ms (p90 5.30 / 0.99). After the review fixes (cell budget, span clamps, clipped strokes),
on main, 2026-12-20, one agent building: md parse 43.3 ms; full layout 114 frames / 287 ms; steady 0.18 ms; wheel med
0.28 ms (p90 0.33); edit frame med 0.43 ms (p90 1.30).

### Settings per workspace, stored as differences, export and import (WP6)

`config.json` holds only the keys that differ from the defaults plus `excludes_rev` / `themes_rev`; a workspace file may
carry a `settings` object of overrides for the keys in `iron_sheets_core::overrides::WORKSPACE_KEYS`. Tests: core
`overrides::tests::*` (diff save, old full file, fresh config keeps its migrations, merge with bad keys, routing,
export/import round trip and ignored keys), `workspace::tests::settings_overrides_round_trip_and_a_broken_value_loads_as_none`,
app-core `settings_model::tests::{rows_of_the_per_workspace_sections_map_to_workspace_keys_and_others_stay_global,
a_workspace_override_stays_in_its_workspace_and_saves_to_its_file, import_replaces_the_settings_and_reports_ignored_keys}`,
kittests `settings_scope::*` (no leak into another workspace, no mark for one frame after a global change, pins equal to the global value, half-typed text never reaching the global config, also on quit); review fixes: core `a_foreign_key_in_the_workspace_file_never_captures_changes`, `import_of_a_plain_config_drops_runtime_keys_silently_and_runs_migrations`, `a_file_over_one_megabyte_is_rejected`, `unpin_restores_the_global_value_of_the_row_keys`, app-core `foreign_keys_in_a_workspace_file_are_stripped_and_reported_once`, `overrides_of_a_fresh_rootless_workspace_are_saved`.

Cost on the UI thread (`cargo test -p iron-sheets-core --release --lib bench_route_and_merge -- --ignored --nocapture`,
2000 runs): routing the effective config back before a save or after a Settings change takes 0.4 us without workspace
overrides (a clone, as before) and 154 us with two overrides (both configs serialised and compared); merging the
overrides at start or on a workspace switch takes 83 us. A config save still serialises on the persist thread; nothing
runs per frame or per keystroke in the editor.


### View switches, Back after a new note, PDF arrow keys, caret height, wrapped line spacing (r5 view)

Back to a note after creating a note (or opening any empty one) left the editor blank while the preview came back: the editor's empty-text branch dropped its row cache but kept the layout key, and the note's text hashed to the same key on return, so nothing was laid out again. The empty branch now invalidates the key (`view_switch::back_after_creating_a_note_restores_both_split_panes`).

The caret is as tall as the font at the caret, not the row: `Canvas::text_caret` takes the glyph before the caret (or after it at a row start) and uses its ascent and font height, so with line spacing the caret sits on the text, and a bigger heading font gives a taller caret; rows without visible glyphs (rendered blocks in Live) keep the row, an empty row takes the base font's height centred in the bottom row height of the row, where typed text will sit (`spacing::the_caret_on_an_empty_line_sits_where_typed_text_will_be`); Up/Down at the edges of an embed compare whole rows, not caret heights (`caret_width::caret_keeps_the_font_height_and_centres_on_the_text_with_line_spacing`: 16 px at line spacing 1 and 2, same offset to the text). The caret width at a line start stays `floor(1.5 * ppp)` (checked in the crops of `caret_width` shots; the existing col-0 assertion passes).

"Wrapped lines use the same spacing" (default on, unchanged look) and "Wrapped line spacing" (0.5-3, default 1, capped at the line spacing so it can only be tighter: a wider value would stretch every row of every line, `spacing::a_wider_wrapped_spacing_never_spreads_separate_lines`; both are per-workspace keys like the other spacings): off, the editor stretches the rows of a unit by the wrapped spacing (`Sections::wrap_factor`) and puts the rest of the line spacing above the first row (`first_row_min_height`, like heading and list spacing), so separate lines keep their distance and the rows of a wrapped line sit closer; estimates of not yet laid out units carry the same first-row lead (`Metrics::lead`), so scroll maps stay right. Editor only; the preview keeps one line height for all rows. Test `spacing::wrapped_rows_can_use_their_own_spacing` (row distances, a click on the second row, Up and Down between the rows). Keystroke cost, perf profile, `keystroke_100k` key frame medians, base (main) and this branch run alternately three times: base 0.40 / 0.51 / 0.43 ms, after 0.45 / 0.42 / 0.47 ms; `editor_line_spacing_typing` key frames within the same noise (e.g. 100,000 lines, [1.5, 1.5, 1.5]: base 0.50 / 0.61 / 0.73, after 0.86 / 0.48 / 0.63 ms). No regression; with the default the code path is the same as before (the wrapped factor equals the line factor).

### Menus, settings and dialogs (UX pass, 2026-12-20)

Menus: File, Edit, View, Go, Workspace, (Collaboration), Help, each in groups of at most seven rows with submenus; a
separator with no visible row after it is not drawn. Menu rows use the command titles (also in the palette and on
Settings > Keyboard); renamed titles keep the old one as a palette search alias (`command::TITLE_ALIASES`). Quit is
the last File row with Ctrl+Q by default (rebindable). Edit > Undo, Redo, Cut, Copy, Paste and Select all act on the
widget that had the keyboard focus before the menu opened (the find field, a dialog field, or else the editor; its
text selection is restored first) and are greyed when neither exists (Preview, PDF, image tabs). Destructive confirms
(Clear undo histories, Delete workspace, close a busy terminal, Git delete branch / remove remote / discard) focus
Cancel; Enter does nothing harmful. Status-bar errors of a failed save (Retry = Save all; Save as... when the file is read-only or its folder is gone) and
a missing workspace folder (Add folder...) carry an action button. Settings: "Changed only" lists every option off its
default across all pages (breadcrumb "Changed settings"); settings window frame with 200 pointer moves, perf profile:
Changed only off 0.34 ms median (p90 0.35), on 0.32 ms (p90 0.37) (`settings_changed_only_frame_cost`), so the
per-frame default comparison needs no cache. Indented rows under a switch that is off are hidden (a search or "Changed only" still lists them, greyed). Keyboard page:
grouped by menu plus "Editor" and "Palette only", Bound by default, a click on a group header folds its rows
(a folded group keeps its header row, so `show_rows` keeps one row height); a filter text searches all commands. The UX
screenshot tour: [guide.md](guide.md) (`IRON_SHEETS_UX_TOUR=1`).

### One Typst preview per main file, failed opens, marks on inline code, HTML in the source (2026-12-22)

Typst preview: a click into an included file (10 + 2 pages, two tabs on one main file, dev build,
`typst_main::a_jump_into_an_included_file_keeps_the_preview`, this Linux box): before, 1 extra compile, the switch frame
(0.87-1.24 ms) showed a skeleton, the pages came back after 13.7 ms at the top of the document. Now 0 compiles, the
switch frame (1.9-3.0 ms, it draws them) has the pages, the offset is unchanged (1190 -> 1190 px).

Opening a file that fails (missing, no permission, not text) from anywhere, also Back / Forward and `iron-sheets://`
links, opens a tab with the reason, Retry, Reveal and Close; the note that was open stays.

Selection in the preview and `==highlight==` in Source and Live are drawn over the background of inline code.

HTML in the Markdown source: tag names, attribute names, values and entities have their own colours, also in a tag that
spans lines or has a blank line inside (up to 32 lines). Keystroke in a 100 KB note, incremental highlighter: 0.006 ->
0.006 ms; window highlighter at 1 / 5 / 10 MB: 0.059 / 0.292 / 1.128 -> 0.051 / 0.276 / 1.177 ms; first window at 10 MB:
6.61 -> 6.42 ms. A note full of tags (every line a candidate) costs 0.055 / 0.482 / 1.689 ms per keystroke and 37.8 ms
for the first window at 10 MB.

### Several windows, workspace switching, unused untitled notes (2026-12-22)

Several processes share one config folder. Cost (dev build, best of 50,
`cargo test -p iron-sheets-app-core --lib -- --ignored --nocapture instances::tests::timing`, this Linux box; a session
of 55 tabs with 30 history entries each, 49 KB):

| | before | after |
|-|-|-|
| app start: count the start, lock the session | - | 0.027 ms |
| each command: hold the open untitled notes | - | 0.010 ms |
| save a workspace file (background worker; UI thread on a switch or quit) | 1.03 ms | 1.47 ms (read, merge, write under the lock) |
| save the settings | 0.45 ms | 0.90 ms |
| save a note of 10 KB on NVMe (save worker, with fsync) | 8.47-8.69 ms (no lock) | 8.53-8.84 ms (lock per path) |

Another window that holds the save lock delays a save by its own save time, at most 2 s. The search for unused untitled
notes starts after frame 3 on its own thread.

### Copy with formatting (2026-12-23)

Copy in the Markdown preview puts HTML next to the plain text, pictures, diagrams and formulas embedded as `data:` URLs;
"Copy note as rich text" (palette `edit.copy_rich`) does it for the whole note.

Measured (same command with `rich_perf`): a note of 381 KB with 200 formulas and 10 photos. The frame that copies takes
0.40 ms, the worst frame while the copy is built 1.1 ms (idle 0.49 ms). The plain text is there at once, the HTML after
1.5 s: 4.1 MB with all ten photos (3000 x 2000 with gradient and grain, half JPEG, half opaque PNG, scaled to 1600 px),
within the 11 MiB for X11; Wayland and Windows allow 32 MiB. A note with 1 400 different formulas took 9.4 s in the
background: each is rendered at print colour and size once.
What a program makes of the pasted HTML is its own matter; no word processor or mail program has been tried yet.

### First hours of use (2026-12-26)

What a new user meets, played headless in English and German: [guide.md](guide.md) has the behaviour, the tests are in
`crates/app/tests/it/first_use.rs`.

- Settings search compares each word of the search with label, help, page, headings and the extra words of
  `settings_model::keywords`, folded like quick open. Settings frame while a search is typed, perf profile, base and
  this branch alternately three times (`settings_sections_cost_and_idle_repaints`): "e" 0.36 -> 0.65 ms, "font size"
  0.43 -> 0.60 ms, no match 0.40 -> 0.58 ms median. No cost without a search, so there is no cache.
- Known file errors are shown in plain, translated words (`command::error_text`); others keep the text of the system.
- The workspace search runs again when the folders of the workspace change: what is
  indexed is searched at once, and once more when the new folder is indexed; the selected hit stays selected.
- While the workspace search is shown, its results follow the notes (`SearchModel::refresh`): 500 ms after the last change,
  typed text included, the search runs again on its thread and the new results replace the old ones in one step.
  A key typed beside 5,000 results in 17,014 notes, median of 120 (range of five interleaved runs, load below 1.2, `big_search_typing`):
  before 0.51 ms (0.50-0.52), after 0.52 (0.50-0.53) with pauses in which a search starts; the frame that swaps 5,000 results
  takes 2.7 ms (2.6-2.9). A hidden panel searches nothing.
  Tests: kittest `search_fresh::*`.

## An everyday session

Second pass over the findings (2026-12-27, tests in `crates/app/tests/it/everyday_use.rs`):

- Links and pictures to missing files are grey like a missing wiki link. The index answers first, then a stamp taken in
  the background; blocks with such links are laid out again only when `Index::name_generation` changes.
- Every pane that shows a note after a restart loads it in the background, after the active one.
- "Find and replace" is a command; Replace all tells the number. Everyday words in `TITLE_ALIASES` lead to their command.
- Before -> after, medians of three alternating runs (`--profile perf`): 600 KB note in Split keystroke 0.45 -> 0.45 ms,
  idle 0.23 -> 0.23 ms; 100 KB in Preview keystroke 0.28 -> 0.27 ms; first frame 4.77 -> 4.77 ms; idle frame with 3
  panes and 60 tabs 0.36 -> 0.38 ms.

## PDFs, pictures and exports

Measured headless with `crates/app/tests/perf/pdf_perf.rs` (`--profile perf`, files made by the test, textures up to
16384 px a side), before and after alternately, medians of 5 runs with the range (2026-12-27):

|what|before|after|
|-|-|-|
|600 page PDF, another word in the search|3911 ms (3839-3987)|3.3 ms (3.1-3.3)|
|600 page PDF, textures after 40 pages at 400 %|1.6 GB|876 MB|
|300 pictures in a note, those in view after a fast scroll|878 ms (787-908)|74 ms (61-82)|
|6000 x 4000 JPEG in its own tab, seen|750 ms (717-809)|243 ms (228-252)|
|12,000 x 9,000 JPEG in its own tab, seen|1599 ms (1549-1675)|847 ms (818-865)|
|the same two, in full sharpness|749 / 1598 ms|868 / 1896 ms|
|12,000 x 9,000 JPEG in a note|813 ms (760-817)|593 ms (577-623)|

- PDF search reads from the page in view on and jumps to the first match from there. The worker keeps the text of the
  pages it has read (up to 64 MB a file), so later words need no page again. The first search still reads every page:
  about 6.3 s for 600 full pages, with frames below 3 ms (median of the longest frames).
- Page textures: 192 MB a file, but at least 16 pages. After a rewrite the old pages come on top of that; each
  goes when its new version is drawn or fails, all of them when the file cannot be read or is closed.
- A page the user asks for or scrolls to wins over a search jump, also over a first match that is found later.
  With the search open, a rewrite or an edit of a live Typst note searches again without moving the view.
- A PDF or picture that is written again stays on screen with its place until the new one is drawn
  (`pdf::a_pdf_written_again_keeps_its_pages_and_place_until_the_new_ones_are_drawn`,
  `images::an_image_changed_on_disk_is_decoded_again`).
- Pictures in view are decoded before those scrolled past. A picture above 16 megapixels in its own tab shows an averaged
  smaller version first, at its final size.
- The status bar says "Exporting..." while an export runs (700 sections: PDF 1.0 s, PNG 2.3 s, Markdown 0.6 s; longest
  frame 0.7 ms), with "Cancel export" beside it (`Engine::cancel_exports`, checked between pages and before each file).
- Every export (PDF, PNG, SVG, HTML, Markdown, text, D2, settings) writes each file under a temporary name in the target
  folder and renames it (`textio::atomic_write`, as notes are saved): a full disk, a cancel or a quit leaves the old file or
  the new one, never a cut one. So the folder has to be writable, not only the file. One file per page: the pages finished
  before a failure or cancel stay and the message says how many ("Export cancelled after 9 of 201 files"). Markdown
  writes its equations and the text together at the end. Quitting waits up to 2 s for the file that is being written.
  The file with the chosen name is also flushed to the disk (about 5 ms); page files and equations are not
  (`atomic_write_unflushed`): 200 pages as SVG 1012 -> 49 ms, as PNG 2476 -> 1284 ms against a flush for each (written
  straight to the target: 25 and 1476 ms; medians of 7 alternating runs, NVMe with btrfs).
- The end message counts the pictures of the note that were not found and names the first; a failure gives its reason
  before the path.
- A PDF page that cannot be drawn says so in its place, with Retry; one whose text cannot be read says so while the
  pointer is on it. Neither is asked for again until Retry, another zoom (drawing only) or a new version of the file. Retry reads the file from the disk again.

## A day of writing (2026-12-27)

- Completion lists (wiki links and tags, math, Typst, D2) open above the line when less than 300 px are free below it and
  there is more room above, and are never higher than the free side, down to a window 300 px high. Before, at the end of a note they covered the line being written and the status bar
  (`writing_day::a_completion_list_never_covers_the_line_being_written`).
- A find match is marked on every row it stands on. A match at the start of a wrapped row was an empty mark at the end of
  the row above (`writing_day::a_find_hit_is_marked_where_its_words_stand_when_the_line_wraps`).
- A double-click selects one word, wherever on the word it lands, also in the preview; its first and last letter took the
  space or the next word along (`writing_day::a_double_click_on_any_part_of_a_word_selects_that_word`).
- List items pasted into an empty list item continue the list (`writing_day::list_items_pasted_into_a_new_item_join_its_list`).
- Tab in a table row that is still short goes to its missing cell instead of adding a row.
- Several list items copied from the preview are a list in the plain text too (markers, numbers, task boxes, nesting,
  empty lines only where the list has them), so pasted into a note they are the list they were. One item is only its text.
- Typst completion: names that begin as typed (upper or lower case) come first, the shorter one before the longer one
  (`#te`: `text` before `terms`; `al`: `alpha` before `Alpha`).
- Measured with a 3,700-word Markdown note and a 23-page Typst note (perf profile, headless, without the graphics card,
  medians of 5 alternating runs, the same before and after these changes): a key takes 0.3-0.7 ms in Source and Live,
  0.9-1.2 ms in Split with the Markdown preview in the same frame, 0.7-1.1 ms in a Typst note; 200 pasted lines 0.7-2.0 ms;
  longest frame 7.8 ms (zoom in Split). A Typst note is compiled anew about 63 ms after a key, of which 60 ms are the
  pause the preview waits for by design (`DEBOUNCE`).

## Online-only files and file metadata (Windows, 2026-12-31)

- A file with `FILE_ATTRIBUTE_OFFLINE`, `RECALL_ON_OPEN` or `RECALL_ON_DATA_ACCESS` is not read by the index, the
  workspace search, the prefetcher, the backlink context, the rename preview or the search for a Typst main file
  (`tree::online_only`). The index stores it with modification time 0, so it is read once the attribute is gone,
  also from the disk cache. A link update after a rename still reads the notes it has to rewrite.
- The index takes the attributes from metadata it already has. The search asks the open file for them
  (`GetFileInformationByHandleEx`, one call per file). 2000 notes on a loaded machine, best of 9 alternating runs:
  search 79 ms before, 73 ms after; warm index 19.5 ms before, 18.1 ms after. 20,000 notes, warm index done, 3 runs:
  66-187 ms before, 71-140 ms after.
- Saving stays a write to a temporary file and one rename. Before it, named streams are copied to the temporary file
  and, if the old file has access rules of its own (or does not inherit), its access rules (`crates/core/src/carry.rs`).
  `ReplaceFileW` was not used: it can fail with the old file already renamed away (errors 1176 and 1177). Not carried
  over, as before: owner, audit rules, creation time, object id, NTFS compression and EFS encryption.
- Time per save of 4 KB, median of 300, 7 alternating runs: without streams 2.4-2.5 ms before and 2.6-2.9 ms after
  (flushed), 1.9-2.1 and 2.3-2.4 ms (unflushed); with one named stream 2.4-2.6 and 4.3-4.6 ms (flushed), the stream
  being written and flushed on its own.

### Start-up on Windows: where the time goes, and why the OpenGL driver is not loaded ahead (2026-12-31)

The first frame comes about 200 ms after the start (release, RTX 4060). Most of it is the driver (temporary milestones, thin LTO, medians of 8 runs; ms):

|step|ms|
|-|-|
|process start to `main`|13|
|event loop, storage, egui context|4|
|window|11|
|WGL display: `opengl32.dll` and the vendor driver load|138|
|pixel format choice, context, surface|15|
|`egui_glow` painter (shaders)|31|
|app state, fonts|10|
|first pass, paint, swap|25|

Tried and left out: a thread that loads the driver while the window is made. Only the overlap is saved, because the main thread then waits for the same load.

- With a thread that ends after the load, the app can hang for good before its window shows: the driver's thread-exit code waits for the main thread, which waits in `wglMakeCurrent` for the loader lock. Seen once in about a hundred normal starts of a measuring run, not in 414 later ones; with 40 such threads ending one after another 5 of 14 starts hung.
- With threads that never end 0 of 75 starts hung under the same load, but the first frame came only about 4 ms sooner (244 -> 240 ms, 50 starts each, alternating).

Every hang and the 244 -> 240 ms comparison were measured while the Windows session was locked; the 414 starts without a hang ran unlocked. So the hang is not shown on an unlocked screen, and the gain there may differ.
