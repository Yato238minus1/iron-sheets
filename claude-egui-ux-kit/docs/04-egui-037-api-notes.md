# 04 · egui 0.37 API Notes — VERIFIED facts & how to verify any API

**Why this file exists:** most training data and tutorials cover egui ≤ 0.31. egui
0.37 renamed or removed several central APIs. Code written from memory will not
compile. Every row below was verified by actually compiling a full eframe app
against egui/eframe **0.37.0** (rustc 1.100, `cargo check` clean, binary linked —
see `reference/feeling-fast-demo/`).

## 1 · What broke in 0.37 (verified)

| Older egui (wrong in 0.37) | 0.37 reality |
|---|---|
| `impl eframe::App { fn update(&mut self, ctx: &Context, frame) }` | The required method is **`fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)`**. There is an optional `fn logic(&mut self, ctx, frame)` for hidden-window work. Get the context with `ui.ctx()` (clone it if you need it after mutable borrows). |
| `egui::TopBottomPanel::top("id")`, `SidePanel` | Replaced by a unified **`egui::Panel`**: constructors `Panel::top(id)`, `Panel::bottom(id)`, `Panel::left(id)`, `Panel::right(id)`; sizing via `.default_size(f32)`, `.exact_size(f32)`, `.min_size/.max_size`, `.resizable(bool)`, `.frame(Frame)`; `.show(ui, \|ui\| …)` takes the **Ui** — not the context. |
| `egui::CentralPanel::default()` | Use **`CentralPanel::default_margins()`** (bg + margins) or `CentralPanel::no_frame()`; `.frame(Frame)` to customize; `.show(ui, …)`. |
| `ctx.set_style(style)` / `ctx.style()` | **`ctx.set_theme(egui::Theme::Light)`** (there is `ThemePreference` too) and **`ctx.style_mut_of(egui::Theme::Light, \|style: &mut Style\| …)`**. `ThemePreference: From<Theme>` exists. |
| `RichText::strong(bool)`, `.weak(bool)` | **No-arg builders**: `.strong()`, `.weak()`. Conditional: `let t = if on { t.strong() } else { t };` |
| `egui::Id::new("x")` | Deprecated (warning). Use **`egui::Id::unique("x")`** or `IdSalt::new`. `Area::new(id: Id)` signature is unchanged. |
| `Frame::none()` | **`Frame::NONE`** const. `Frame::default().fill(c).stroke(Stroke::new(w, c))` works. |
| assuming `egui::FontId` missing | `egui::FontId` **is** re-exported (from epaint). Use `FontId::proportional(f32)` / `FontId::monospace(f32)`. |
| `Painter` deref tricks | `ui.painter()` borrows `ui` immutably — `let p = ui.painter().clone();` then use `p` while also calling `&mut ui` helpers. |
| `run_native` creator returning `Ok(App)` | Must return **`Ok(Box::new(App::new(cc)))`** — `AppCreator` boxes a `dyn App`. `eframe::Result<T = (), E = Error>` alias exists. |

## 2 · Stable APIs (verified in 0.37, same for years)

- `ctx.input(|i| i.time)` → f64 seconds; `i.unstable_dt` → f32 seconds; `i.key_pressed(egui::Key::Enter)`.
- `ScrollArea::vertical().auto_shrink(false).show(ui, …)` and **`.show_rows(ui, row_height, total_rows, |ui, rows: Range<usize>| …)`** (windowing).
- `ui.allocate_exact_size(Vec2, Sense::click()/hover())` → `Response`; `resp.clicked()/hovered()/lost_focus()`; `resp.rect`.
- Painters: `rect_filled(rect, radius_f32, color)`, `circle_filled(center, r, color)`, `text(pos, Align2::…, s, FontId::…, color)`, `galley(pos, galley, fallback_color)`, `line_segment([a,b], stroke)`, `Shape::convex_polygon(vec![Pos2…], color, Stroke::NONE)`, `Shape::line(pts, stroke)`.
- `egui::Area::new(Id::unique("x")).anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0,-46.0)).order(egui::Order::Foreground).movable(false).show(ctx, …)`.
- `egui::Grid::new("id").striped(true).show(ui, |ui| { …; ui.end_row(); })`.
- `egui::Slider::new(&mut v, 0.0..=3000.0).text("latency").suffix(" ms")`; `ui.toggle_value(&mut b, "offline")`; `ui.add_enabled(cond, egui::Button::new("x"))`; `ui.small_button("x")`; `Button::new(text).fill(color)` (`.small()` ok).
- `egui::TextEdit::singleline(&mut s).hint_text("…").desired_width(f32)`.
- `Visuals` fields verified: `panel_fill`, `window_fill`, `faint_bg_color`, `extreme_bg_color`, `selection.bg_fill/.stroke`, `widgets.{inactive,hovered,active}.{bg_fill,weak_bg_fill}`; `style.spacing.item_spacing`.
- `Color32::from_rgb/from_rgba_unmultiplied`, `.r()/.g()/.b()`; `layout_no_wrap(text, font, color)` for galleys.
- `ctx.request_repaint()`; `Context` is cheaply clonable.

## 3 · How to verify any API yourself (anti-hallucination protocol)

Before using any egui API not covered above, verify against the **pinned version**:

1. **docs.rs** (fast): `https://docs.rs/egui/<version>/egui/` and
   `https://docs.rs/eframe/<version>/eframe/` — check the exact method signature.
2. **Local registry source** (offline, exact):
   ```bash
   find ~/.cargo/registry/src -maxdepth 2 -type d -name "egui-<version>"
   grep -rn "pub fn show" ~/.cargo/registry/src/*/egui-<version>/src/containers/panel.rs
   ```
   This is how every row in §1 was verified (e.g. `epi.rs` trait listing shows
   `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame);` as the required method).
3. **Compile probe**: add the call, run `cargo check`, read the error — a mismatched
   signature names the expected types ("expected `&Context`, found `Context`" is
   literally how the Panel/creator issues were found).
4. Never copy egui code from older tutorials/blog posts without re-checking §1.

## 4 · Warnings you may see and their meaning

- `use of deprecated associated function egui::Id::new` → switch to `Id::unique` (or
  `IdSalt::new` for locally-unique salts).
- `method update is not a member of trait eframe::App` + `missing: ui` → you are on
  0.37 with 0.25-era code; rename `update` → `ui` and take a `&mut egui::Ui`.
- `expected Box<dyn App>, found App` → wrap the app: `Ok(Box::new(App::new(cc)))`.
- `types differ in mutability` on a panel `.show(ctx, …)` → panels take `&mut Ui`.
- `cannot borrow *ui as mutable … also borrowed as immutable` → clone the painter or
  reorder so the immutable borrow ends first.

## 5 · If the project pins a different version

`docs/01/02/03` describe *patterns*; only §1/§2 are version-bound. If `Cargo.toml`
pins e.g. `0.31` (which uses `App::update(ctx)`, `TopBottomPanel`, `ctx.set_style`),
re-run the verification protocol for the pinned version and adjust: the reference
crate demonstrates 0.37; the pattern logic ports 1:1, the signatures don't. State
the version you verified against in the implementation log.
