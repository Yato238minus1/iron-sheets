# ADR: Declarative Plugin Visual Effects & Theme Neon Glow

## Context

Atmospheric visual customizations (external neon theme glow, an interactive 3D note-graph Galaxy view with a black hole, typewriter column spotlight with period-accurate font + operator ligatures, CRT power-on and phosphor overlays, animated cyber code blocks, and syntax color glow) were requested without bloating minimal builds or letting untrusted WASM code execute arbitrary native/GL code.

## Decision

1. **Declarative Host-Rendered Visual API (`visual` permission)**
   - WASM plugins request `permissions.visual = true` in `plugin.toml`, gated independently in **Settings > Plugins** and suppressed automatically when Professional mode disables effects.
   - Instead of exposing raw OpenGL handles or frame callbacks to WASM, plugins emit declarative `EffectsPatch` objects and `Panel.galaxy` specs; the host validates ranges, resolves command IDs strictly against declared `[[commands]]`, and owns all rendering, shaders, font loading, and repaint budgets.
   - A 64 KB `load_state` / `save_state` JSON request lets stateful visual plugins persist toggle preferences across restarts.

2. **Theme Neon Glow**
   - External TOML themes accept optional `glow = true` and `glow_color = "#rrggbb"`, rendering feathered multi-ring accent pills and caret halos only in dark mode without altering stock built-in themes.

3. **Metric-Matched Typewriter Font + Inline Ligatures**
   - Courier Prime (OFL-1.1) is lazily loaded only when the typewriter effect is enabled under `feature = "plugins"`.
   - Operator ligature runs (`->`, `<-`, `=>`, `<=>`, `!=`, `<=`, `>=`, etc.) outside literal code (unless `ligatures_in_code`) are routed to `"typewriter-lig"`, which pairs Lilex Regular with `FontTweak { scale: 0.87, y_offset_factor: 0.04 }` to match Courier Prime's x-height (`0.451` vs `0.516`) and baseline.

4. **Cross-Platform OpenGL ES 3.0 / Core 3.3 Hygiene**
   - All custom shaders avoid attributeless VAOs (`gl_VertexID` bitmasks), bind explicit triangle/quad vertex buffers, avoid undefined `smoothstep(hi, lo, x)` edge ordering and `pow(0.0, y)` calls, use polynomial `hash12`/`hash22` instead of high-multiplier `sin()` PRNGs, explicitly disable `FRAMEBUFFER_SRGB` when not on ES, and restore GL state cleanly — fixing Windows driver divergence vs Linux where the black hole distortion and galactic dust fog failed to render.
   - Full CPU `egui::Painter` fallbacks exist for headless tests and non-GL backends.

5. **Zero-Idle-Repaint & Per-Frame Budgets**
   - Galaxy graph layout builds asynchronously on a background thread.
   - CRT boot stops requesting repaints after completion or Esc/click skip; CRT overlay and cyber code blocks trigger zero idle repaints unless hovered or `flicker && animations` is active.
   - Per-token color glow shares one feathered-pill mesh helper capped at 160 pills per pane per frame.

## Consequences

- Minimal builds (`--no-default-features`) incur zero dependency, binary-size, or runtime cost.
- All visual effects stay within sub-millisecond typing deltas (`<= +0.21 ms` median on 100 KB notes under `--profile perf`) and keep ~120+ FPS headroom even on 2 000-note Galaxy scenes.
