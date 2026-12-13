# PR Summary: Theme Neon Glow & Declarative Plugin Visual Effects API

## Overview

Adds opt-in neon glow support for external themes and a sandboxed, host-rendered visual effects API (`permissions.visual`) for WASM plugins, plus cross-platform OpenGL/CPU rendering fixes tested on Linux and designed for identical Windows GL behavior.

## Branches & Changes Merged into `main`

1. **`feat/theme-neon-glow`**
   - Added `glow` and `glow_color` fields to external TOML themes (`crates/core/src/themes.rs`).
   - Added feathered pill accent & caret glow in `crates/ui-egui` (`caret.rs`, `editor/view.rs`, `theme.rs`).
   - Documented in `docs/themes.md`.

2. **`feat/plugin-visual-api`**
   - Added `permissions.visual` manifest flag, `PluginGrant.visual` config grant, **Settings > Plugins** toggle, EN/DE localization.
   - Added `HostReq::LoadState` / `HostReq::SaveState` (64 KB persistent per-plugin state).
   - Added `Reply.effects` (`focus_spotlight`, `crt_boot`, `crt_screen`, `code_blocks`, `color_glow`), `Panel.galaxy`, resolution & Professional-mode suppression in `crates/app-core/src/plugins/{abi,visual,galaxy,module,worker}.rs`.

3. **`feat/plugin-galaxy-crossplatform-gl`**
   - Implemented `crates/ui-egui/src/plugin_visual/{galaxy,galaxy_gl}.rs` and wired into `plugin_pane.rs` & `app.rs`.
   - Fixed Windows/Linux WebGL/GL shader discrepancies (explicit fullscreen triangle & unit quad VBOs, zero `gl_VertexID`, no inverted `smoothstep(hi, lo, x)`, polynomial `hash12` noise, `pow(max(..., 1e-5), ...)`, `FRAMEBUFFER_SRGB` disabled).
   - Added layered galactic dust fog and accretion disk in CPU fallback + GPU error HUD tooltip.

4. **`feat/plugin-typewriter-font-ligatures`**
   - Bundled Courier Prime (OFL-1.1) lazily loaded under `plugins`.
   - Added `typewriter-lig` family scaling Lilex Regular via `FontTweak { scale: 0.87, y_offset_factor: 0.04 }` and operator splitting in `editor/highlight.rs`.
   - Implemented `crates/ui-egui/src/plugin_visual/spotlight.rs` with GPU & CPU column spotlight, twilight sparkles, smooth caret tracking, and `exit_cmd` pill.

5. **`feat/plugin-crt-effects`**
   - Implemented `crates/ui-egui/src/plugin_visual/crt.rs` with 4-phase CRT boot-up animation (Esc/click skippable, zero idle repaints after completion) and non-interactive full-window CRT overlay (scanlines, aperture-grille stripes, vignette, curvature, optional flicker).

6. **`feat/plugin-codeblocks-and-color-glow`**
   - Implemented `crates/ui-egui/src/plugin_visual/codeblock.rs` (`Holo`, `Ember`, `Cyberpunk`, `Theme` palettes, hover vertical scan sweep, pulsing inset border glow, optional flicker, uppercase language badge, copy button) wired into both Markdown preview and Markdown editor.
   - Generalized feathered glow to per-token color-matched pills in editor & preview (160 pills/frame cap) + optional focused UI ring glow (`include_ui`).

7. **`docs/pr-plugin-visual-api`**
   - Updated `docs/plugins.md`, `docs/features.md`, added `docs/adr/plugins-visual-effects.md` and `PR_SUMMARY.md`.

8. **`fix/plugin-ux-crt-typewriter-startup`**
   - Added declarative `Reply.settings` rendered natively under each plugin in **Settings > Plugins**.
   - Auto-started runnable `permissions.visual` plugins on startup so CRT boot & initial effects run at app launch rather than when opening the Plugins sidebar.
   - Added `hide_chrome` and `center_height` (`0.5`) to `focus_spotlight` for distraction-free centered Typewriter Focus Mode.
   - Upgraded CRT screen overlay (bezel, inner rim reflection, aperture-grille triad, visible flicker hum + sweeping refresh bar) and `Theme` code block palette contrast.

## Performance (`--profile perf`, Linux)

| Benchmark | Baseline | Active | Delta |
|---|---:|---:|---:|
| `perf_theme_glow_100k_typing` | 0.61 ms med | 0.78 ms med | +0.17 ms |
| `perf_plugin_typewriter_100k_typing` | 0.65 ms med | 0.86 ms med | +0.21 ms |
| `perf_plugin_crt_overlay_frame` | 0.26 ms med | 0.33 ms med | +0.07 ms |
| `perf_plugin_color_glow_100k_typing` | 0.62 ms med | 0.80 ms med | +0.18 ms |
| `perf_plugin_codeblock_fx_scroll` | 0.28 ms med | 0.32 ms med | +0.04 ms |
| `perf_plugin_galaxy_2000_notes` | — | 4.39 ms (galaxy) / 8.33 ms (solar) | — |
