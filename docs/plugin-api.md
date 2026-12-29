# Iron Sheets Plugin API Reference (`api = 1`, `api_minor = 2`)

This document describes the complete JSON + WebAssembly + OpenGL/GLSL plugin API implemented across `iron-sheets-core`, `iron-sheets-app-core`, `iron-sheets-ui-egui`, and `iron-sheets-plugin-sdk`.

For packaging, building, installing, and the `sample-wordcount` / `sample-chess` walkthroughs, see [plugins.md](plugins.md). For architectural decisions, see [adr/plugins-extensible-api.md](adr/plugins-extensible-api.md).

### Versions

Manifests declare `api = 1`. Additions that old plugins can ignore raise the minor version, which the host reports as `api_minor` in the `start` event and in `app_info`:

| `api_minor` | Added |
|---|---|
| 0 | everything below not marked otherwise |
| 1 | surfaces: `DecoSpan.surfaces` / `tooltip`, decorations and context menu items in the preview, `surface` / `surfaces` in `EditorSnapshot`, `surface` in `context_menu`, context menu targets `source` / `live` / `preview` |
| 2 | `preview_underlay` layer; `camera_3d` panes with `camera` events and camera uniforms; `heading_jump` and `pane_rect` in `EditorSnapshot`; `glyph_substitutions` in `editor_style`; `u_editor_edit`; `output_target` together with `feedback`; higher shader, pass and render target limits; canvas `drag` buttons `primary_shift` / `secondary` / `middle` (they were `primary`); `editor_underlay` / `editor_overlay` and `editor_rect` / `SurfaceSnapshot.rect` cover the whole pane; `u_theme_bg` / `u_theme_panel` are the editor and bar backgrounds |

### Surfaces (`api_minor = 1`)

A note is shown on up to three *surfaces*: `source` (editor), `live` (editor, Live mode) and `preview` (rendered Markdown). Plugins describe text by **source byte ranges**; the host applies the same reply on every surface:

| Plugin API | Source | Live | Preview |
|---|---|---|---|
| `decorate` / `DecoSpan` | yes | yes | yes (mapped onto the rendered text; `bold`/`italic` not mapped) |
| `DecoSpan.surfaces` | filter | filter | filter |
| `EditorSnapshot` (`viewport_changed`, `editor_state`) | `surfaces[]` entry | `surfaces[]` entry | `surfaces[]` entry |
| `context_menu` items | `target` `source`/`editor`/`all` | `live`/`editor`/`all` | `preview`/`all` |
| draw layers / shaders | `editor_overlay`, `editor_underlay` | same | `preview_underlay` (`api_minor = 2`), `preview_overlay` |

To special-case a surface, list it in `DecoSpan.surfaces`, pick a context menu `target`, or read `surface` on the event or snapshot. Old plugins keep working: their decorations and `all` context menu items now also appear in the preview.

---

## 1. Manifest (`plugin.toml`)

```toml
id = "larp"                      # [a-z0-9-]{1,40}, equals folder name
name = "Larp FX"                 # max 40 chars
version = "0.2.0"
api = 1
wasm = "larp.wasm"               # default "plugin.wasm", max 8 MB

[permissions]
read = true                      # read notes, index, editor snapshot, workspace graph, tags, search
write = false                    # edits, insert, create note, set_selection
visual = true                    # GPU shaders, draw layers, HUDs, toolbar, statusbar, ctxmenu, widgets, fonts, textures, editor_style
theme = true                     # runtime theme_overrides / tints + theme_changed & get_theme
input = true                     # tick, keyboard/pointer/scroll/focus/idle events
network = false                  # HTTP requests via host
network_domains = []             # up to 32 allowed domains (e.g. ["api.open-meteo.com", "*.github.com"])

[events]
startup = true                   # send start immediately when host loads/enables plugin
tick_hz = 60                     # 0..=60 Hz opt-in frame tick (0 or omitted = zero idle repaints)
input = true                     # receive key, pointer, scroll, idle, focus events
tab_switch = true                # receive tab_switch events
theme_changed = true             # receive theme_changed when active theme or tokens change
viewport = true                  # receive viewport_changed on scroll/caret/visible structure changes
context_menu = true              # receive context_menu clicks
save = false
doc_changed = false
doc_changed_ms = 300             # min 50 ms
index = false
decorate = false                 # needs read = true
panel = false

[[commands]]
id = "toggle-crt"
title = "Larp: Toggle CRT"

[[panes]]
id = "canvas"
title = "Larp Visualizer"

[[views]]
id = "constellation"
title = "Constellation Graph"
extensions = ["md"]

[[themes]]
id = "rose"
name = "Rosé Glow"
file = "themes/rose.toml"        # registered as "plugin:larp/rose"

[[fonts]]
id = "display"
file = "assets/Display.ttf"      # registered as "plugin:larp/display"

[[textures]]
id = "noise"
file = "assets/blue_noise.png"   # usable in draw_layers and GPU u_tex0..u_tex5

[[toolbar]]
id = "crt-btn"
title = "CRT"
icon = "sparkles"
cmd = "toggle-crt"
location = "tab_bar"             # "menu_bar" (default) | "tab_bar"

[[context_menu]]
id = "glow-selection"
title = "Glow Selection"
cmd = "toggle-glow"
target = "editor"                # "editor" (source + live) | "all" | "source" | "live" | "preview"
when_selection = true
```

Relative asset paths in `themes`, `fonts`, `textures`, and `read_asset` must stay inside the plugin directory (no leading `/`, no `..`, no control characters).

---

## 2. Permissions & Hard Limits

Every capability requires explicit user approval in **Settings > Plugins**.

| Permission | Enables |
|---|---|
| `read` | `read_note`, `list_notes`, `links`, `backlinks`, `editor_state`, `workspace_graph`, `query_tags`, `search_notes`, `scroll_to`, `open`, `decorate`, note paths in events |
| `write` | `edits`, `insert`, `create`, `set_selection` |
| `visual` | `shaders`, `draw_layers`, `huds`, `status_items`, `toolbar_buttons`, `context_menu`, `editor_style`, `register_fonts`, `register_textures`, `Panel.widgets`, `Panel.canvas`, `Event::ShaderError` |
| `theme` | `theme_overrides` (`tokens`, `tint`), `get_theme`, `theme_changed` (`get_theme` / `theme_changed` also allowed if `visual = true`) |
| `input` | `events.tick_hz` / `set_tick_hz`, `idle_threshold_ms`, `tick`, `key`, `pointer`, `idle`, `tab_switch`, `focus` |
| `network` + `network_domains` | `HostReq::HttpRequest` (sync) and `Reply.http_requests` (async -> `Event::HttpResponse`) restricted to HTTPS (or HTTP loopback) and allowlisted hostnames |

| Resource / Cap | Limit |
|---|---|
| Fuel per call | 190M instructions |
| Guest linear memory | 64 MB |
| JSON event / request / reply | 1 MB |
| `state.json` & `kv.json` (`load_state` / `save_state` / `kv_*`) | 256 KB per file, 256 KV keys |
| Plugin asset read (`read_asset` / `read_asset_base64`) | 1 MB |
| Fonts (`register_fonts`) | 8 per reply, 8 MB TTF/OTF each |
| Textures (`register_textures`) | 16 per reply, max `2048x2048`, max 16 MB RGBA8 |
| HTTP sync / async | 30 req/min/plugin, max 4 async in-flight, max 5 redirects, 256 KB req / 512 KB resp, 5s sync / 15s async timeout |
| `draw_layers` | 16 layers/plugin, 4 096 cmds/layer, 16 384 total cmds; `mesh` 8 192 verts / 24 576 indices; `polyline`/`polygon` 2 048 pts |
| UI surfaces | 8 status items, 8 toolbar buttons, 16 context menu items, 4 HUDs, 256 widgets (max depth 4), 128 settings controls |
| GPU shaders & buffers | 32 shaders (64 KB source each), 32 buffers (16 MB total decoded/plugin), 32 passes, 12 offscreen render targets (32 / 32 / 12: `api_minor = 2`), 64 uniforms/pass, 6 textures/pass |
| `tick_hz` / shader `fps` | `0..=60` Hz (when `0`, zero idle repaints are scheduled) |

---

## 3. Events (`Event`)

Every call receives one JSON object with `"type"`.

| Type | Fields | Subscription / Permission |
|---|---|---|
| `start` | `roots`, `api`, `api_minor` | Always sent on first run / `events.startup` |
| `command` | `cmd`, `arg`, `active` (`{path, version, sel}` when `read`) | Command palette / toolbar / settings / inline tag / status click |
| `save` | `path` | `events.save` |
| `doc_changed` | `path`, `version` | `events.doc_changed` |
| `index_changed` | `generation` | `events.index` |
| `decorate` | `items: [{key, text, skip}]`: one item per source line; the same answer is applied in Source, Live and Preview | `events.decorate` + `read` |
| `panel_row` | `row`, `pane?` | `events.panel` |
| `panel_cell` | `cell`, `pane` | `[[panes]]` |
| `pane_open` | `pane`, `active` | `[[panes]]` or `[[views]]` |
| `http_response` | `id`, `ok`, `status?`, `headers`, `body`, `truncated`, `error?` | `Reply.http_requests` |
| `theme_changed` | `id`, `name`, `dark`, `high_contrast`, `colors`, `extra` | `events.theme_changed` + (`theme` \| `visual`) |
| `tick` | `time_s`, `dt_s`, `frame`, `viewport: [w,h]`, `pointer: [x,y]?`, `pointer_down`, `scroll_delta: [x,y]`, `idle_ms`, `focused`, `caret: [x,y,w,h]?` | `tick_hz > 0` + `input` |
| `key` | `key`, `text?`, `ctrl`, `alt`, `shift`, `meta`, `pressed`, `repeat` | `events.input` + `input` |
| `pointer` | `kind` (`"down"\|"up"\|"move"\|"scroll"\|"click"\|"drag"`), `pos`, `delta`, `button?`, `pane?`, `norm?` (on a canvas, a `drag` has `button` `"primary"`, `"primary_shift"`, `"secondary"` or `"middle"`; the last three: `api_minor = 2`) | `events.input` + `input` (or pane/widget canvas) |
| `camera` | `pane`, `yaw`, `pitch`, `distance`, `target: [x,y,z]`, `aspect` | A pane with `camera_3d`; `events.input` + `input`; `api_minor = 2` |
| `idle` | `idle_ms`, `active` | `events.input` + `input` |
| `tab_switch` | `from?`, `to?`, `tab_id` | (`events.tab_switch` \| `events.input`) + `input` |
| `focus` | `focused` | `events.input` + `input` |
| `viewport_changed` | full `EditorSnapshot` (see `editor_state`) | `events.viewport` + `read` |
| `widget_action` | `surface` (`"hud:<id>"` \| `"pane:<id>"`), `id`, `value` | Any interactive `UiWidget` |
| `context_menu` | `item`, `path?`, `selection?`, `text?`, `surface` (`"source"\|"live"\|"preview"`; in the preview `selection` is `null` and `text` is the selected rendered text) | `[[context_menu]]` or `Reply.context_menu` |
| `shader_error` | `shader`, `error` | GLSL compile/link failure in `visual` shader |

### `EditorSnapshot`

`{active_tab_id, path, version, view_mode, dirty, read_only, selection, carets, caret_rect, editor_rect, window_size, scroll_offset, scroll_delta, viewport_h, content_h, visible_lines, visible_headings, visible_code_blocks, visible_callouts, hovered_link, open_tabs, surface, surfaces, heading_jump, pane_rect}`

- `surfaces` (`api_minor = 1`): one `SurfaceSnapshot` per surface of the active tab painted this frame (two in Split): `{surface, rect, caret_rect, scroll_offset, viewport_h, content_h, visible_lines, visible_headings, visible_code_blocks, visible_callouts}`. Rects are window coordinates; `rect` is the pane, so a `px` draw layer on that pane draws at `x - rect[0]`, `y - rect[1]`.
- `surface` is `surfaces[0].surface`: the editor when one is shown, else the preview. The older top-level fields (`caret_rect`, `editor_rect` = pane rect, scroll, `visible_*`) mirror `surfaces[0]`, so a plugin written before `api_minor = 1` gets preview headings in Preview mode. `hovered_link` comes from the editor only.
- `visible_code_blocks`: `{start_line, end_line, lang, rect, hovered}`. In the editor a fence that begins above the view is reported from the top of the pane; `end_line` of a block that goes on below the view is the last visible line. In the preview `rect` is the code area of the block (its indent applied, without a header above it).
- `heading_jump` (`api_minor = 2`): `[seq, line]` or `null`. Set when navigation (outline, links, `scroll_to`) puts the active tab's cursor on an ATX (`#`) heading; `line` is 0-based and `seq` grows with every jump, so the same heading jumped to twice is seen twice. It keeps the tab's last value.
- `pane_rect` (`api_minor = 2`): `[x, y, w, h]` of a plugin pane's `canvas` in window coordinates while it is on screen, else `null`. There is one value: with several plugin panes visible it is that of the last one painted.

---

## 4. Host Requests (`HostReq`)

Send JSON via `iron::host` (or `iron_sheets_plugin_sdk::request`). Error codes: `-1` bad request, `-2` denied, `-3` unavailable, `-4` not found, `-5` too large.

| Request | Answer | Needs |
|---|---|---|
| `{"type":"read_note","path":"...","live":false}` | `String` or `{"text":"...","version":u64\|null}` | `read` |
| `{"type":"list_notes","under":null}` | `[{path, title}]` | `read` |
| `{"type":"links","path":"..."}` / `backlinks` | `[path]` | `read` |
| `{"type":"log","text":"..."}` | `null` | - |
| `{"type":"load_state"}` | `String` (contents of `state.json`, empty if missing) | - |
| `{"type":"save_state","data":"..."}` | `null` | - |
| `{"type":"kv_get","key":"..."}` | JSON value (`null` if missing) | - |
| `{"type":"kv_set","key":"...","value":...}` | `null` (`value: null` deletes key) | - |
| `{"type":"kv_list"}` | `[String]` | - |
| `{"type":"read_asset","path":"..."}` | UTF-8 `String` | - |
| `{"type":"read_asset_base64","path":"..."}` | base64 `String` | - |
| `{"type":"clock"}` | `{unix_ms, local_hour, local_minute, local_second, utc_offset_s, uptime_ms}` | - |
| `{"type":"app_info"}` | `{version, api, api_minor, dark, professional, animations, os}` | - |
| `{"type":"get_theme"}` | `{id, name, dark, high_contrast, colors: {...}, extra: {...}}` | `theme` \| `visual` |
| `{"type":"editor_state"}` | `EditorSnapshot` (tabs, selection, carets, rects, scroll, visible headings/code blocks/callouts, hovered link with `dwell_ms`, `surface`, `surfaces`; see below) | `read` |
| `{"type":"workspace_graph"}` | `{nodes: [{path, title, tags, headings}], edges: [[from, to]]}` | `read` |
| `{"type":"query_tags"}` | `{tag: [path, ...]}` | `read` |
| `{"type":"search_notes","query":"...","limit":50}` | `[{path, title, line, snippet}]` | `read` |
| `{"type":"http_request","method":"GET","url":"https://...","headers":{},"body":null,"timeout_ms":5000}` | `{status, headers, body, truncated}` | `network` + domain |

---

## 5. Reply Fields (`Reply`)

Every field on the returned JSON object is optional (`{}` is valid).

- **Text & navigation**: `edits`, `insert`, `create`, `open` (`read`), `scroll_to: {line?, offset?}` (`read`), `set_selection: [start, end]` (`write`), `toast`, `invalidate_decorations`.
- **Rich decorations (`decorations`)**: Each `DecoSpan` accepts:
  `range: [a, b]`, `style` (`"custom"|"squiggle"|"underline"|"highlight"`), `fg`, `bg`, `underline_color`, `border_color`, `glow_color`, `glow_radius` (`0..=32`), `bold`, `italic`, `strikethrough`, `inline_before` / `inline_after` (`{text, color?, bg?, cmd?}`), `glyph_replace` (string <= 64 chars, drawn like a `glyph_substitutions` replacement: arrows and a few other symbols as strokes, anything else in the normal font size), `tooltip` (string <= 200 chars, shown on hover; `api_minor = 1`), `surfaces` (`["source"|"live"|"preview", ...]`, absent = every surface, `[]` = no surface; an unknown name counts as no surface and does not fail the reply, so check `api_minor` in `start` before relying on a surface added later; `api_minor = 1`). The preview maps at most 512 spans per rendered block.
  The preview maps every field except `bold` and `italic` (it would have to re-lay out the block).
- **Theme & Editor style**:
  - `theme_overrides`: `{clear?: bool, tokens?: {name: "#rrggbbaa"}, tint?: {color: "#rrggbbaa", strength: f32, scope: "all"|"ui"|"editor"|"accent"}}`
  - `editor_style`: `{clear?: bool, font_family?: "plugin:<id>/<font>" | "sans" | "mono", font_size_delta?: f32, line_height_scale?: f32, column_max_width?: f32, center_caret_y?: f32, hide_chrome?: bool, glyph_substitutions?: [[pattern, replacement], ...]}`
  - `glyph_substitutions` (`api_minor = 2`): the source and Live editor draw `replacement` over each `pattern` (text is not changed), in Markdown documents only (the ones `decorate` asks about). What Markdown marks as code, math, a link URL, wiki link, image, tag, footnote, escape, comment or front matter is left alone. A match is also shown as typed when the focused caret is in or next to it and when it wraps over two rows. Up to 64 pairs, `pattern` 1..8 bytes, `replacement` 1..16 bytes, other pairs are dropped. The list replaces the plugin's earlier one (`[]` empties it); of several plugins one list applies.
- **Assets**: `register_fonts: [{id, file? | bytes_b64?}]`, `register_textures: [{id, kind: "file"|"rgba8", path?, width?, height?, data_b64?, filter?: "linear"|"nearest", wrap?: "clamp"|"repeat"|"mirrored_repeat"}]`.
- **Runtime cadence**: `set_tick_hz: 0..=60`, `idle_threshold_ms: u64`.
- **Native Settings UI (`settings`)**: `SettingControl` array `{group, label, cmd, description?, kind: "toggle"|"slider"|"select"|"text"|"color"|"button"|"label", ...}` rendered under **Settings > Plugins**.
- **Async HTTP (`http_requests`)**: `[{id, method, url, headers?, body?, timeout_ms?}]` -> `Event::HttpResponse`.
- **UI surfaces (`visual`)**:
  - `status_items`: `[{id, text, tooltip?, side: "left"|"right", priority, color?, cmd?, arg?}]`
  - `toolbar_buttons`: `[{id, label, tooltip?, location: "menu_bar"|"tab_bar", active, cmd, arg?}]`
  - `context_menu`: `[{id, label, target: "editor"|"all"|"source"|"live"|"preview", when_selection, cmd, arg?}]` (`editor` = Source + Live, `all` = every surface including the preview)
  - `huds`: `[{id, anchor: "top_left"|"top_right"|"bottom_left"|"bottom_right"|"center"|"caret", offset: [x,y], width? (default: text wraps at the tooltip width, 320 px at 100 %), title?, interactive, widgets: [UiWidget...], clear?}]` An `interactive` HUD is drawn above the `window_overlay` layer, menus above both; a non-interactive one is covered by the overlay.
  - `panel` / `pane`: `{title, rows?, cols?, cells?, widgets?: [UiWidget...], canvas?: "<layer_id>", camera_3d?}`
  - `camera_3d` (needs `canvas`; `api_minor = 2`): the host runs an orbit camera over the canvas. `{yaw?: 0.45, pitch?: 0.52, distance?: 6.2, target?: [0,0,0], fov_deg?: 48, min_distance?: 1.2, max_distance?: 24, reset_seq?: 0}` (angles `yaw` / `pitch` in radians, `pitch` within ±1.38, `fov_deg` within 15..110). Drag orbits, secondary, middle or Shift drag pans, the wheel zooms. The values are read once; change `reset_seq` to apply them again. The plugin gets `camera` events (at most every 120 ms while dragging, then on release and click) and a `pointer` `click`, but no `drag` or `scroll` events from this canvas. Shader passes on `pane:<layer_id>` get the camera uniforms below.
  - `UiWidget` kinds: `label`, `heading`, `button`, `toggle`, `slider`, `select`, `text_input`, `color_picker`, `progress`, `sparkline`, `canvas`, `separator`, `row`, `column`.
- **Layered 2D Draw Lists (`draw_layers`)**:
  Each `LayerPatch`: `{id, target, z, space: "px"|"norm", clear, cmds: [...]}`.
  `target` values: `"window_bg"`, `"editor_underlay"`, `"editor_overlay"`, `"preview_underlay"`, `"preview_overlay"`, `"window_overlay"`, `"pane:<id>"`. `px` coordinates are relative to the target's rect (`editor_overlay`: the editor pane, `preview_overlay`: the preview pane, see `SurfaceSnapshot.rect`). The pane includes the line number gutter and the margins of the readable width (`api_minor = 2`; before, the editor layers and rects covered the text area only).
  `DrawCmd` ops: `rect`, `circle`, `line`, `polyline`, `polygon`, `cubic_bezier`, `text`, `image`, `mesh`, `clip`, `reset_clip`.

---

## 6. GPU Shader API (`shaders`)

Plugins can register GLSL shaders, upload vertex/instance/index buffers, and attach render passes to any of the 7 layers (`window_bg`, `editor_underlay`, `editor_overlay`, `preview_underlay`, `preview_overlay`, `window_overlay`, `pane:<id>`).

### Cross-platform GLSL Portability Rules (Linux OpenGL 3.3 Core & Windows GLES 3.0)
1. **Do NOT write `#version` or `precision` headers** (or if present at the top, Iron Sheets strips them) and write standard **GLSL 330 / 300 es** syntax (`in` / `out`, `out vec4 fragColor;`, `texture(...)`). The host automatically prepends `#version 330 core` on desktop OpenGL and `#version 300 es\nprecision highp float;\nprecision highp int;` on OpenGL ES / ANGLE.
2. **Fullscreen vertex shader**: When `vert` is omitted in `register_shader`, Iron Sheets uses its built-in fullscreen triangle (`layout(location = 0) in vec2 a_pos;`, outputting `out vec2 v_uv;` in `0..1`). It never relies on `gl_VertexID` or attributeless VAOs so it runs identically on Intel/Mesa, NVIDIA, AMD, and ANGLE/Windows.
3. **Shader errors** never panic or unload the plugin: compilation/linking diagnostics are sent back via `Event::ShaderError { shader, error }`.

### Built-in Uniforms & Texture Units

| Name | GLSL Type | Meaning |
|---|---|---|
| `u_time` | `float` | Seconds since host start |
| `u_dt` | `float` | Frame delta in seconds |
| `u_frame` | `int` | Monotonic frame counter |
| `u_resolution` | `vec2` | Target viewport size in physical pixels |
| `u_logical_size` | `vec2` | Target size in logical points |
| `u_dpi` | `float` | `pixels_per_point` |
| `u_mouse` | `vec2` | Pointer position normalized `0..1` inside target rect (`-1` outside) |
| `u_mouse_px` | `vec2` | Pointer position in physical pixels |
| `u_mouse_down` | `float` | `1.0` if pointer button pressed else `0.0` |
| `u_caret` | `vec4` | Caret rect `[x, y, w, h]` normalized to target rect |
| `u_scroll` | `vec2` | `[editor_scroll_offset, scroll_delta_y]` |
| `u_view_proj`, `u_inv_view_proj` | `mat4` | Camera of a `camera_3d` pane (passes on its canvas only; `api_minor = 2`) |
| `u_cam_pos`, `u_cam_right`, `u_cam_up` | `vec3` | Eye position and right / up axes of that camera |
| `u_editor_edit` | `vec4` | `[inserted, deleted, scrolled, 0]`, each `0.0` or `1.0`, on `editor_overlay` in the frame of the change (`0` on other targets). Typed input only; `inserted` ignores line breaks, and a scrolling frame reports only `scrolled`. There, `u_caret` and `u_scroll.x` are also those of this frame (`api_minor = 2`) |
| `u_idle_s` | `float` | Seconds since last user input |
| `u_dark` | `float` | `1.0` dark theme, `0.0` light theme |
| `u_theme_bg`, `u_theme_panel`, `u_theme_text`, `u_theme_accent`, `u_theme_heading`, `u_theme_link`, `u_theme_focus` | `vec4` | Active theme colors (RGBA `0.0..1.0`). `u_theme_bg` is the background behind the editor and preview text, `u_theme_panel` that of the menu bar, status bar and sidebar (the same in dark and high contrast themes). Changed with `api_minor = 2`: before, `u_theme_bg` was the text field background and `u_theme_panel` what `u_theme_bg` is now |
| `u_tex0`..`u_tex5` | `sampler2D` | Plugin-registered textures or offscreen render targets bound via `textures: [{unit: 0..5, tex: "..."}]` (use `"rt:<name>"` to sample an `output_target`) |
| `u_prev_frame` | `sampler2D` | Texture unit `6`: previous frame output when `feedback: true` |
| `u_screen` | `sampler2D` | Texture unit `7`: backdrop pixels copied before pass when `capture_screen: true` |

### `ShaderOp` Operations
- `{"op":"register_shader","id":"crt","vert":null,"frag":"..."}`
- `{"op":"remove_shader","id":"crt"}`
- `{"op":"upload_buffer","id":"pts","kind":"vertex"|"instance"|"index","data_b64":"...","layout":{"stride":16,"instanced":true,"attrs":[{"location":1,"kind":"vec4","offset":0}]}}`
- `{"op":"remove_buffer","id":"pts"}`
- `{"op":"set_pass","id":"main","target":"window_overlay","z":10,"shader":"crt","blend":"alpha","depth_test":false,"uniforms":{"u_strength":{"t":"float","v":0.4}},"textures":[],"draw":{"kind":"fullscreen"},"capture_screen":true,"feedback":false,"output_target":null,"resolution_scale":1.0,"animated":true,"fps":60,"enabled":true}`
- `{"op":"remove_pass","id":"main"}`

`blend` modes: `"alpha"`, `"premultiplied"`, `"additive"`, `"multiply"`, `"screen"`, `"replace"`.
`draw` kinds: `fullscreen`, `arrays` (`vertex_buf`, `instance_buf?`, `mode`, `first`, `count`, `instances`), `elements` (`vertex_buf`, `instance_buf?`, `index_buf`, `mode`, `index_count`, `instances`).

### Multi-Pass Chaining & Offscreen Render Targets (`output_target`)
Passes can render into up to **12 named offscreen RGBA8 render targets** (`api_minor = 2`) per plugin (`output_target: "<name>"`, `resolution_scale: 0.125..=1.0`) and subsequent passes can sample them via `textures: [{unit: 0..5, tex: "rt:<name>"}]`:
- When `capture_screen: true` and `output_target` are combined on Pass 1, the host captures the live viewport into `u_screen` first, then binds the offscreen FBO (with `u_resolution` and `u_dpi` scaled by `resolution_scale`).
- `output_target` with `feedback: true` (`api_minor = 2`) makes `<name>` a ping-pong pair at `resolution_scale`: `u_prev_frame` is the pass's previous output, later passes sample the latest one as `"rt:<name>"`, and nothing is composited to the screen (`feedback` without `output_target` still composites). A `feedback` pass set to `enabled: false` frees that pair; enabled again, it starts from a transparent `u_prev_frame`.
- A pass cannot sample its own `output_target` (`"rt:<name>"` matching `output_target`) in the same draw.

For example, a crisp **2-pass separable Gaussian bloom** sets Pass 1 (`z: 5`, `capture_screen: true`, `output_target: "bloom_h"`, `blend: "replace"`) for horizontal extraction/blur, and Pass 2 (`z: 6`, `textures: [{unit: 0, tex: "rt:bloom_h"}]`, `blend: "screen"`) for vertical blur onto the editor.

### Copy-Paste GLSL Examples

#### A. CRT Post-Processing Pass (`window_overlay`, `capture_screen: true`, `blend: "replace"`)
```glsl
in vec2 v_uv;
uniform sampler2D u_screen;
uniform vec2 u_resolution;
uniform float u_time;
out vec4 fragColor;

void main() {
    vec2 cc = v_uv - 0.5;
    float r2 = dot(cc, cc);
    vec2 uv = v_uv + cc * r2 * 0.08;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        fragColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    vec2 texel = vec2(1.5 / max(u_resolution.x, 1.0), 0.0);
    float r = texture(u_screen, uv + texel).r;
    float g = texture(u_screen, uv).g;
    float b = texture(u_screen, uv - texel).b;
    float scan = 0.92 + 0.08 * sin(uv.y * u_resolution.y * 1.5);
    float vig = 1.0 - r2 * 0.55;
    fragColor = vec4(vec3(r, g, b) * scan * vig, 1.0);
}
```

#### B. Caret Trail / Bloom Feedback Pass (`editor_overlay`, `feedback: true`, `blend: "additive"`)
```glsl
in vec2 v_uv;
uniform sampler2D u_prev_frame;
uniform vec4 u_caret;
uniform vec4 u_theme_accent;
uniform float u_dt;
out vec4 fragColor;

void main() {
    vec4 prev = texture(u_prev_frame, v_uv) * exp(-u_dt * 6.0);
    vec2 c_center = u_caret.xy + 0.5 * u_caret.zw;
    float d = length((v_uv - c_center) * vec2(1.8, 1.0));
    float glow = smoothstep(0.04, 0.0, d) * step(0.0001, u_caret.w);
    fragColor = prev + vec4(u_theme_accent.rgb, 1.0) * glow * 0.45;
}
```

#### C. 3D Instanced Galaxy / Constellation (`pane:constellation` or `window_bg`, `Arrays` with `instance_buf`)
Vertex shader (`vert`):
```glsl
layout(location = 0) in vec2 a_quad;          // unit triangle/quad vertex
layout(location = 1) in vec4 a_star;          // xyz position + size
uniform vec2 u_resolution;
uniform float u_time;
out float v_size;

void main() {
    float c = cos(u_time * 0.15), s = sin(u_time * 0.15);
    mat2 rot = mat2(c, -s, s, c);
    vec3 p = a_star.xyz;
    p.xz = rot * p.xz;
    float z = max(p.z + 2.5, 0.2);
    vec2 proj = p.xy / z;
    float aspect = u_resolution.x / max(u_resolution.y, 1.0);
    gl_Position = vec4((proj + a_quad * a_star.w) / vec2(aspect, 1.0), 0.0, 1.0);
    v_size = a_star.w / z;
}
```
Fragment shader (`frag`):
```glsl
in float v_size;
uniform vec4 u_theme_heading;
out vec4 fragColor;
void main() {
    fragColor = vec4(u_theme_heading.rgb, clamp(v_size * 12.0, 0.0, 1.0));
}
```

#### D. Ambient Falling Petals / Aurora Weather (`window_bg`, `animated: true`, `fps: 60`)
```glsl
in vec2 v_uv;
uniform float u_time;
uniform vec4 u_theme_accent;
out vec4 fragColor;

float hash(float n) { return fract(sin(n) * 43758.5453123); }

void main() {
    float wave = sin(v_uv.x * 6.0 + u_time * 0.6) * cos(v_uv.x * 2.5 - u_time * 0.4);
    float aurora = smoothstep(0.6, 0.0, abs(v_uv.y - 0.25 - 0.12 * wave));
    vec3 col = u_theme_accent.rgb * aurora * 0.18;
    for (int i = 0; i < 16; i++) {
        float fi = float(i);
        vec2 p = vec2(fract(hash(fi * 13.7) + 0.04 * sin(u_time + fi)),
                      fract(hash(fi * 7.3) + u_time * (0.04 + 0.03 * hash(fi))));
        float d = length((v_uv - p) * vec2(1.6, 1.0));
        col += u_theme_accent.rgb * smoothstep(0.012, 0.002, d) * 0.35;
    }
    fragColor = vec4(col, clamp(aurora * 0.2 + 0.15, 0.0, 0.35));
}
```

---

## 7. Theme & Assets Guide

1. **Custom Theme `extra` fields**: Themes like `themes/rose.toml` can place custom top-level tables/keys (`glow = true`, `glow_color = "#..."`, `star_color = "#..."`, `[circadian]`). All unparsed top-level TOML keys arrive intact inside `ThemeSnapshot.extra` in `Event::ThemeChanged` and `HostReq::GetTheme`.
2. **Runtime Tint & Token Overrides**: Reply with `theme_overrides: { tokens: { "editor_bg": "#..." }, tint: { color: "#ff9966", strength: 0.18, scope: "all" } }`. Overrides layer dynamically over the user's selected theme without mutating `base_model`, so repeated ticks or theme reads never compound tints.
3. **Shipping Themes in Plugins**: Add `[[themes]]` in `plugin.toml`; users can pick them in Settings under `plugin:<plugin_id>/<theme_id>`.
4. **Custom Fonts & Textures**: Declare `[[fonts]]` / `[[textures]]` in `plugin.toml` or upload at runtime via `register_fonts` / `register_textures`, then reference `"plugin:<plugin_id>/<id>"` in `editor_style.font_family`, `DrawCmd::Text`, `DrawCmd::Image`, or shader `textures`.

---

## 8. Larp & `LarpIdeas.md` Feature-to-API Mapping

| Larp / `LarpIdeas.md` Feature | Plugin API Primitives Used |
|---|---|
| CRT scanlines, curvature, chromatic aberration | `shaders` (`window_overlay`, `capture_screen: true`, `u_screen`, `u_resolution`, `blend: "replace"`) |
| Glow / bloom, soft cursor trails | `shaders` (`editor_overlay`, `feedback: true`, `u_prev_frame`, `u_caret`, `blend: "additive"`) |
| Rain, snow, sakura petals, fireflies, aurora | `shaders` (`window_bg`, `animated: true`, `fps: 60`) or `draw_layers` |
| Constellation / 3D note galaxy view | `[[views]]` + `HostReq::WorkspaceGraph` + `shaders` (`pane:<id>`, instanced `upload_buffer` + `draw: Arrays`, `depth_test: true`) + `Event::Pointer` |
| Real-time weather sync | `permissions.network = true` + `network_domains` + `Reply.http_requests` -> `Event::HttpResponse` |
| Circadian rhythm / time-of-day tinting | `HostReq::Clock` + `Event::ThemeChanged` (`ThemeSnapshot.extra`) + `Reply.theme_overrides` (`tint`) |
| Rosé / custom theme visual effects | `[[themes]]` + `ThemeSnapshot.extra` + `DecoSpan` (`glow_color`, `border_color`, `inline_after`) |
| Typewriter centering & distraction-free chrome | `Reply.editor_style` (`center_caret_y`, `column_max_width`, `hide_chrome`) |
| Dynamic font / typography per mood | `[[fonts]]` / `register_fonts` + `Reply.editor_style` (`font_family`, `font_size_delta`, `line_height_scale`) |
| Floating stats / pomodoro / ambient HUD | `Reply.huds` (`anchor: "top_right"` or `"caret"`, `UiWidget` progress, sparkline, toggles, buttons) |
| Status bar indicator & toolbar toggles | `Reply.status_items`, `Reply.toolbar_buttons` (`menu_bar` / `tab_bar`), `[[toolbar]]` |
| Persistent presets & native Settings controls | `load_state`/`save_state`/`kv_*` + `Reply.settings` (`toggle`, `slider`, `select`, `color`) |
| Word-flow sparkline, interactive tag badges | `DecoSpan` (`inline_before`/`inline_after` clickable `cmd`, `glyph_replace`) + `UiWidget::Sparkline` |
