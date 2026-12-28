# iron sheets

Native Markdown + Typst note editor written in Rust.

Where to look: how things work today `docs/guide.md` and `docs/features.md`, why they are that way `docs/adr/`, known limits and unstated contracts `docs/issues/` (read the ones of the module you touch), status vocabulary `docs/README.md`. When this file and the code disagree, the code is right: fix this file in the same change.

This file holds for every checkout. Settings of one computer (paths, memory limits, launch scripts, build slots) go to `AGENTS.local.md`, which git ignores; read it too if it exists.

## Goals (acceptance criteria)

- **Performance first, everywhere**: app start, opening notes, typing. Function and layout matter; visual design does not.
- Obsidian-style wiki-links (`[[Note]]`, `[[Note|alias]]`, `[[Note#Heading]]`, `![[embed]]`) and tabs.
- Full GitHub-flavored Markdown.
- Typst: `.typ` notes with live preview, Typst math inside Markdown, and a Tinymist-style "draw a symbol to find it" panel.
- Synchronized scrolling between source and preview.
- Workspaces instead of a vault folder: one workspace holds several root folders from anywhere on disk.
- Hundreds to thousands of files: lazy loading, background indexing, virtualized lists.
- Targets: Linux (Wayland) and Windows.

## Layout

|crate|name|description|
|-|-|-|
|core|iron-sheets-core|no GUI deps: app dirs/config, workspaces, text IO, file tree model, index + cache, link resolution, fuzzy match, search, file watching|
|md|iron-sheets-md|no GUI deps: comrak -> flat block model with source lines, editor syntax highlighter, text-editing helpers
|symrec|iron-sheets-symrec|hand-drawn symbol recognizer (font glyph templates)|
|typst-engine|iron-sheets-typst|Typst world, compile/render workers, math snippets, symbol table, .typ highlighting
|app-core|iron-sheets-app-core|no GUI deps: `AppState<U>`, `Command` + `execute`, docs, tabs, scroll contract, keymap, settings/palette/find/search/links/outline/statusbar/theme models; optional `typst` feature|
|ui-egui|iron-sheets-ui-egui|egui/eframe frontend: frame loop, all widgets, editor, previews, Typst UI, theme-to-egui, native dialogs (rfd), syntect highlighting; optional extra syntaxes via `assets/syntax/*.packdump` (not committed; embedded by `crates/ui-egui/build.rs`, built by `examples/mksyntax.rs`, guide: `docs/optional-syntaxes.md`)|
|app|iron-sheets|thin: binary + lib over the egui frontend (cargo feature `ui-egui`, default and required) that re-exports it; holds the kittest UI tests (test binaries `it`, `perf`, `tabset`; `collab` and `webview` need their feature). Optional modules are cargo features (README Features table, `scripts/check-features.sh`); tabs, sidebar views, splits and windows share one layout model (`crates/app-core/src/layout.rs`) and one widget (`crates/ui-egui/src/dock/`; bar controls and tab content in `tab_ui.rs`; `docs/adr/ui-one-dock.md`); with `webview` (off by default) a browser tab on Linux is drawn by a helper process: this binary started as `iron-sheets --webview-helper` (`src/webview_helper.rs`, WebKitGTK 4.1; `main` checks that argument before anything else), one process per tab, line protocol `crates/app-core/src/webview/protocol.rs`; Windows shows the page in-process as a WebView2 child window (`crates/ui-egui/src/webtab_win.rs`)|

Crates do not depend on each other except `app-core` (depends on core, md and optionally typst-engine), `ui-egui` (app-core, core, md, symrec, typst-engine) and `app` (app-core, ui-egui). Versions in use: egui/eframe 0.38, Typst 0.15.1, comrak 1.4. Read the crate sources in the cargo registry instead of trusting memory; these versions are recent.

## App architecture (crates/app-core, crates/ui-egui, crates/app)

- Renderer: glow. 
- `iron_sheets_app_core::state::AppState<U>` is a plain struct with public fields; `U` is the frontend's module state in `state.ui`. ui-egui defines `EguiUi` (theme, panels, editor, previews) and `type AppState = AppState<EguiUi>`; widgets take `&mut AppState` and read `state.ui.editor` etc. (take a module's state out with `std::mem::take`, call the module, put it back). Model data the core needs (palette model, dialogs, settings state, search/find/reveal requests, symbol insert mode) is a plain core field. No `Deref` wrapper (it would break disjoint borrows).
- Frontend seam for commands: `iron_sheets_app_core::command::execute` runs every framework-free command and hands back the ones that need the frontend (dialogs, exports, dock) as `Some(cmd)`; `iron_sheets_ui_egui::command::execute` wraps it and finishes those. `collect_shortcuts` (egui key input) lives in ui-egui. `CommandInfo::make` takes `&Tabs`.
- Modules never call each other for side effects. They push `Command`s onto `state.commands`; `command::execute` runs the queue at the start of the next frame.
- Documents: `DocStore` holds one `Doc` per path (text buffer, version counter, save state). Tabs reference docs by path; a tab restored from a session loads its file only when first shown.
- Scrolling contract: each tab has `editor_scroll` and `preview_scroll` of type `PaneScroll` (`offset`, `viewport_h`, `content_h`, `force: Option<f32>`, `user_scrolled`, `map: ScrollMap` = source line -> y in that pane). A pane fills only its own `PaneScroll`; `scrollsync::sync` couples the two. Panes never reach into each other.
- Typst-backed features reach the UI through traits in `services`, so everything except the Typst modules builds and runs without the `typst` feature. `--no-default-features` alone selects no frontend and fails by design (`compile_error!`); use `--no-default-features --features ui-egui`.
- UI verification: tests in `crates/app/tests/` use the helpers in `tests/common` to drive the app headless and write PNG screenshots; look at the screenshots before reporting.

## Rules

Performance
- Nothing slow on the UI thread. File walking, indexing, Typst compiles, image decoding and syntax-set loading run on background threads and report back through channels.
- Nothing runs before the first frame unless that frame needs it. Typst, syntect, extra fonts and the index are initialised lazily.
- Every list or document view is virtualized: only what is visible is laid out and painted.
- Cache by content hash, invalidate narrowly. An edit must not redo work for unchanged blocks.
- Measure before and after any performance claim; numbers go in `docs/features.md` (the README keeps one line per feature and links there).

Portability
- Must build (use `cargo check`) for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`. No Unix-only API without `cfg`. Prefer pure-Rust dependencies over C libraries.
- Use `Path`/`PathBuf` joins, never string concatenation with separators. Do not call `fs::canonicalize` (it yields `\\?\` paths on Windows); use `std::path::absolute`.
- Notes may have CRLF line endings and a BOM: normalise in memory, restore on save.

Code
- No `unwrap()`/`expect()` on anything that depends on user files or input; errors surface in the UI.
- A new capability with a heavy dependency gets a cargo feature (on in `default`, off in the minimal build). A `#[cfg(feature)]` comes with its one-line row in the README Features table (detail in `docs/features.md`), its name in the `ALL` list of `scripts/check-features.sh`, and tests that carry the same cfg. Config fields never disappear (old configs must load); only their Settings rows and effect do.
- Keep dependency versions aligned with the ones `typst` already pulls in (see the root `Cargo.toml` comment).
- After a dependency or bundled-asset change (Cargo.lock, fonts, syntaxes), run `scripts/third-party-licenses.py` and commit `THIRD-PARTY-LICENSES.txt`; a new license outside its GPL-3.0 compatible list needs the user's decision, not an edit of the list.
- No comments in Rust code (only `// SAFETY:`). Decisions go to `docs/adr/`, known limits and unstated contracts to `docs/issues/`. `scripts/check-comments.py` enforces it as a ratchet against `scripts/comment-baseline.txt`; the `/delete-comment` skill removes the old ones.
- Docs status: every docs/issues file and docs/plans file carries a status line (`Status:` after `Where:` in issues, `Status YYYY-MM-DD:` on line 3 of plans; docs/README.md); fixing an issue deletes it; `scripts/open-work.py --check` must pass.
- `iron-sheets-core` stays free of GUI and Typst dependencies and is unit-tested.

## Commands

```sh
cargo run -p iron-sheets                       # dev build (opt-level 1, hot dependencies 3)
cargo run -p iron-sheets --release             # optimised build
cargo test --workspace                     # all tests
cargo fmt --all && cargo clippy --workspace --all-targets --all-features -- -D warnings   # both checked by CI
cargo test -p iron-sheets --profile perf --test perf -- --nocapture --test-threads 1   # perf tests (release speed, thin LTO)
cargo check -p iron-sheets --target x86_64-pc-windows-msvc   # Windows type-check
cargo check -p iron-sheets --no-default-features --features ui-egui,wayland,x11   # minimal (Linux needs a windowing backend)
cargo check -p iron-sheets-app-core --no-default-features     # core alone
cargo check -p iron-sheets-ui-egui --no-default-features --features wayland   # egui frontend without Typst
cargo test -p iron-sheets --test it          # UI tests (kittest, screenshots in target/ui-shots/); also `tabset`; `--features d2,git,office,plugins` for the tests of those
cargo test -p iron-sheets-md --test it        # core, md and typst-engine each have one `it` binary
scripts/check-features.sh [feature...]        # each optional feature left out of the full set, then alone on minimal + typst; CARGO=<cmd> picks cargo
scripts/check-comments.py                     # comment ratchet; --update lowers the baseline, --list shows comments, --same-code proves comment-only edits
scripts/third-party-licenses.py [--check]     # regenerate (or verify) THIRD-PARTY-LICENSES.txt and the GPL-3.0 license compatibility
I18N_BLESS=1 cargo test -p iron-sheets-app-core --lib i18n   # regenerate en.ftl after new `tr()` texts; add the German to de.ftl by hand
scripts/open-work.py [--check|--count]        # open work from docs/issues and docs/plans
```

Perf loop without rebuilding: `cargo test -p iron-sheets --profile perf --test perf --no-run` prints the binary path after `Executable`; run it from `crates/app` with `<filter> --nocapture --test-threads 1`. A no-op cargo call does not rebuild ui-egui.

Linux release builds link with RELR and identical code folding (`crates/app/build.rs`): they need lld (rustc's default there) or mold, not GNU ld, and glibc 2.36+ at runtime. Compile times: `scripts/build-times.sh`, numbers in `docs/features.md`.

Windows type-check from Linux: install the target once (`rustup target add x86_64-pc-windows-msvc`). Crates without C code check as is. Anything that depends on Typst runs the `psm`/`stacker` build scripts, which compile C, so they need an MSVC-compatible compiler (`clang-cl`, `llvm-lib`) and Windows CRT/SDK headers, for example:

```sh
# cargo-xwin downloads the MSVC CRT and Windows SDK headers itself (needs network on first use)
cargo xwin check -p iron-sheets --target x86_64-pc-windows-msvc

# or plain cargo with headers you already have; the Wine paths below are an example, they differ per distribution
CC_x86_64_pc_windows_msvc=clang-cl AR_x86_64_pc_windows_msvc=llvm-lib \
CFLAGS_x86_64_pc_windows_msvc="-imsvc /usr/include/wine/msvcrt -imsvc /usr/include/wine/windows -D__WINESRC__" \
cargo check -p iron-sheets --target x86_64-pc-windows-msvc
```

On Windows itself a plain `cargo check` is enough.

Commits: nobody commits to `main` or pushes unless the user asked for it. An implementation agent commits only on its own `batch/<name>` branch, and only when its brief says so.

## Definition of done

Run what applies, read the whole output, and report each as passed, failed or not run (with the reason):

- [ ] a new test fails without the change and passes with it
- [ ] tests of every crate you touched, `--test it` once in full at the end, with `--no-fail-fast`
- [ ] `cargo fmt --all --check`; clippy with `--workspace --all-targets`, with and without `--all-features`, `-D warnings`
- [ ] minimal build and Windows type-check; `scripts/check-features.sh <feature>` for a feature you touched
- [ ] `scripts/check-comments.py`, `scripts/open-work.py --check` (one error per line, never only the last line), `scripts/third-party-licenses.py --check`
- [ ] UI change: you looked at the screenshot; frame or keystroke path: numbers before and after
- [ ] docs: guide and features when behaviour changed, new texts through `tr()` with German, a renamed command keeps its old title in `command::TITLE_ALIASES`
- [ ] your own diff read once more and simplified; temporary files removed

## Test traps

- A timing test or a slow number under load proves nothing. Run it again alone, before and after interleaved, and never drop or weaken a change because of one slow run.
- `cargo test -p iron-sheets-app-core` needs `--features pdf-view`; without it a palette test fails on an unchanged tree.
- Run a new perf test in the debug profile too: only there egui's `debug_assert`s fire.
- Tests never touch the user's clipboard, screen, browser or config; programs and links open through `opener::launch`, which stays off in tests.
- On Linux, UI tests and app-core unit tests keep temp files and trash in one folder `.ist-*` in the temp directory (`crates/app-core/src/run_folder.rs`) and remove it at the end; only a killed run leaves one, which the next UI test run removes. Tests of other crates may still leave folders (typst-engine: `iron-sheets-typst-test-*`, `isheets-md-starts-*`): look at them, then remove what your run made.
- Input from files can be hostile: give new parsers and layouts a limit on size, depth and time, and a test with an extreme file.

## Working with several agents

- Run only as many building agents at once as the memory allows: a full build with tests takes several GB of RAM and well over 10 GB of disk per build directory. Limit jobs with `CARGO_BUILD_JOBS` and `--test-threads`. Agents that only read may run beside them.
- Each implementation agent gets its own git worktree on its own branch, so a half-edited file never breaks another agent's build: `git worktree add target/agents/<name>/repo -b batch/<name>` (`target/` is ignored, so the worktrees never show up in `git status`).
- Build output goes to a few fixed, reused directories, one per concurrently running agent (`CARGO_TARGET_DIR`), never a new one per agent. Worktrees that share one can get each other's program without a warning: touch the sources before the first build and compare the files before measuring.
- Each agent keeps `target/agents/<name>/PROGRESS.md` while working (done, half done, next step with its command, what was tested on which commit), so that someone else can go on at any time, and ends with a report (in `target/agents/<name>/REPORT.md` or its final message).
- The orchestrator keeps `target/agents/RESUME.md`: packages, branches, states, decisions, open questions to the user. When the user says stop: agents save and commit on their branch, nothing keeps running, RESUME.md is brought up to date. Work goes on only when the user says so.
- A report is a claim: check the commit, the diff and the test output before you build on it or tell the user.
- Merge: commit the agent's worktree on its branch, bring it up to date with main, run the checks on that state, then merge it into main with `--no-ff`.
- Do not run `cargo clean`: `target/agents/` holds the agent worktrees, progress files and reports.

## Working style for implementation agents

- Smallest complete change, reuse what exists, no speculative options. Known limits get an issue in `docs/issues/` (problem, where, fix), never a code comment.
- Work in thin slices, build and test each; test-driven development for new logic and bug fixes (failing test first); measure first for anything on the frame or keystroke path.
- The report lists what the review of the own diff found and what was fixed.
- Before every merge into main, the orchestrator has the diff reviewed by a fresh-context reviewer and fixes confirmed findings first. One feature branch per work package, `--no-ff` merge, verified gates before each commit.

## Rules for subagents

- You own only the files named in your brief. Do not edit other crates, the root `Cargo.toml`, or `AGENTS.md`; if you need a change there, say so in your report.
- Several agents may build at the same time. Always use the build directory and job limit from your brief, and run from your worktree root. After editing a `Cargo.toml`, run `cargo metadata --no-deps >/dev/null` at once so a broken manifest is found right away.
- Never wait for a process with a loop like `until ! pgrep -f "cargo test"`: `pgrep -f` matches the loop's own command line, so it never ends. Run the long command in the background and wait for its notification. If you must poll a file, give the loop a time limit (`timeout 1800 bash -c 'until ...; do sleep 15; done'`) and start at most one such loop per job.
- No network use other than cargo fetching crates. No system package installs. No commits outside your own branch, no push, no bare `git stash` (worktrees share it).
- Stop only processes you started. On a stop message: save PROGRESS.md, commit on your branch, end.
- Verify before reporting: the Definition of done above. If a check cannot run in your environment (no Windows target, no C toolchain), say so in the report instead of skipping it silently.
- The API in your brief is a contract. Keep the names and shapes; add what you need; list every deviation in the report.
- Report format: public API as implemented (signatures only), deviations, test and measurement results with numbers, known gaps. Be exact about what you verified and what you did not.

## UX rules (function & layout only; visual design is out of scope)

- Every async crossing (file IO, indexing, Typst compile, decode, highlighting) has a designed state: idle / waiting (lightweight placeholder, final geometry) / ready / empty / failed. No blank panes, no lone spinners, no silent failure.
- Render from what you already have: open docs paint from DocStore on the switch frame; preview re-renders keep the previous render visible; staleness is a statusbar cue, never a wait.
- Nothing on the keystroke path waits on background work; preview/compile is debounced; syntax highlighting is incremental (content-hash blocks).
- Lists (tree, results, outline, palette, symbols) are virtualized and open with keyboard-first semantics; first result preselected; Enter runs, Esc cancels.
- Errors surface in the UI (statusbar/toast pattern) with a retry or next action; dead wiki-links and unreadable files get designed states; no unwrap/expect.
- Repaint only while work is pending or the caret blinks; idle repaints ≈ 0.
- A toggleable debug overlay shows fps, frame ms and in-flight jobs; every performance change on the frame/keystroke path ships with before/after numbers in the report and in `docs/features.md`.
- egui/eframe APIs are verified against the registry sources before use; pattern code is ported from `claude-egui-ux-kit/reference/feeling-fast-demo/` (adapted to `AppState<U>` + `state.commands`), not reinvented.
