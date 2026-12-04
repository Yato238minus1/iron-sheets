# 03 · Architecture Guide — how the UX machinery is structured in egui

egui is immediate-mode: `App::ui` runs every frame and the UI is a function of the
state in your app struct. Everything in this guide follows from that fact.

## 1 · App struct layout

Global services and per-screen state machines live side by side. Services (net,
cache, toasts, stats) are fields; each screen owns a plain state struct. Destructure
at the top of `ui()` so closures get **disjoint field borrows** (this is the borrow
discipline of immediate mode):

```rust
struct App {
    // services
    net: Net, cache: SwrCache, toasts: Toasts, stats: Stats,
    // per-screen state machines
    feed: FeedTab, profile: ProfileTab, /* … */
    active: Tab,
}

fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    self.stats.push_frame(ctx.input(|i| i.unstable_dt));

    let App { net, cache, toasts, stats, feed, profile, .. } = self; // disjoint &muts

    egui::Panel::top("sim").default_size(58.0).show(ui, |ui| net::sim_panel(ui, net));
    egui::Panel::bottom("hud").default_size(48.0).show(ui, |ui| hud::draw(ui, stats, net, cache));
    egui::CentralPanel::default_margins().show(ui, |ui| { /* tab bar + match active */ });
    toasts::draw(&ctx, toasts, now);
    if animating { ctx.request_repaint(); }
}
```

Rules: a tab draws with `(ui, &mut its_state, &mut net, &mut toasts, now)` — only the
services it needs; never pass `&mut App` into a draw function (it re-locks everything).

## 2 · The async spine — request registry (never callbacks, never blocking)

One `Tag` enum, monotonic request ids, and completions routed by tag. Requests carry
their rollback/reconcile context so handlers stay small.

```rust
pub enum Tag { FeedLoad, Like { idx: usize, prev: u32 }, Send { msg: u64 },
               ProfileFetch, Prefetch { route: usize }, Note { idx: usize } }

pub struct Completed { id: u64, tag: Tag, ok: bool, gen: usize, latency_ms: f32 }

fn route(&mut self, c: Completed, now: f64) {
    self.stats.push_latency(c.latency_ms);
    match c.tag {
        Tag::Like { idx, .. } => self.feed.on_like_done(idx, c.id, c.ok, now, &mut self.toasts),
        // …one arm per tag…
    }
}
```

**Two interchangeable engines, one UI:**

- **Frame-driven timers (reference crate, zero threads):** `Net::spawn` records a
  deadline; `Net::poll(now)` returns everything finished since last frame. Perfect for
  tests, demos, and deterministic screenshots.
- **Real async (production):** worker threads or tokio tasks own the actual I/O and
  push `Completed` values into `std::sync::mpsc`. The only change in `ui()`:

```rust
while let Ok(c) = self.rx.try_recv() { self.route(c, now); }   // once per frame, non-blocking
```

Worker-side sketch (keep it boring):

```rust
let (tx, rx) = std::sync::mpsc::channel();
std::thread::spawn(move || {
    let resp = http.post(url).json(&body).send();        // blocking here is fine
    let _ = tx.send(Completed { id, tag, ok: resp.is_ok(), .. });
});
```

Never: `std::thread::sleep`/I/O in `ui()`, `Arc<Mutex<App>>`, or callbacks that touch
widgets. The channel *is* the contract.

## 3 · Cache layer

One `SwrCache` keyed by stable strings (`"profile"`, `"feed:{id}"`):

- `peek(key)` — pure read, safe every frame (no counter inflation);
- `record(hit)` — mount-scoped accounting;
- `put(key, gen, now)` — silent swap, returns the generation it replaced;
- `is_stale(key, now)` — TTL badge only; freshness never gates rendering;
- dedup lives at the call site: `if inflight.is_some() { return }` — one fetch per key.

Entries store a **generation** so a revalidate visibly swaps newer data (and the demo
regenerates content per gen so you can see it work). Map `gen` → your real versioning
(ETag, updated_at, cursor).

## 4 · Global services

| Service | Responsibility | Reference |
|---|---|---|
| `Net` (engine) | spawn/poll, latency+loss+offline simulation, outbox for held writes | `net.rs` |
| `SwrCache` | render-from-cache, revalidation, TTL, hit ratio | `cache.rs` |
| `Toasts` | async outcome surfacing (success/error/rollback), auto-dismiss | `toasts.rs` |
| `Stats` | fps ewma, frame history, p75 latency, jank counter | `hud.rs` |
| `theme::apply` | one `Style`/palette for the whole app, set once at startup | `theme.rs` |

## 5 · Recommended module tree

```
src/
  main.rs            # eframe bootstrap, run_native, App::ui, routing
  net.rs             # request registry engine (Tag/Completed/poll or channel)
  cache.rs           # SwrCache
  toasts.rs          # toast stack
  hud.rs             # metrics strip + Stats
  theme.rs           # palette, badge, style application
  skel.rs            # skeleton painters, shimmer, veil, ease
  data.rs            # models (Post, …) + deterministic sample data
  tabs/              # one file per screen; each owns its state struct
    mod.rs           # shared row renderers (geometry twins of skeletons)
    feed.rs profile.rs settings.rs …
```

## 6 · Integrating into an existing project (the migration strategy)

Do **not** rewrite screens wholesale. In order:

1. **Foundation first (P0/P1):** pin the version, add `theme.rs`, `hud.rs`/`Stats`,
   `toasts.rs`, the request registry, repaint policy. These are screen-agnostic.
2. **Sweep per screen:** for each screen, identify its async reads/writes, then attach
   the registry (reads become tag-routed fetches), then its designed wait states
   (skeleton/empty/error), then cache, then optimistic writes.
3. **Keep old behavior behind the new machinery:** the screen's public draw signature
   may stay; only its data sources change.
4. **Metrics last-measured, first-claimed:** after each migrated screen, check the HUD
   (fps, jank 0, hit ratio rising) before moving on.

## 7 · Immediate-mode borrow & state tricks (pitfalls)

- `let p = ui.painter().clone();` before calling other `&mut ui` helpers — `painter()`
  borrows `ui`.
- Mount logic must run **once per navigation**, not per frame: keep a `needs_mount`
  flag or an `enum ScreenState` transition, or you will spawn infinite fetches.
- Per-frame reads that count things (cache hits, views) must not live in the render
  path — count at decision points (mount, completion) instead.
- `Range<usize>` from `show_rows` is exclusive at the end; prefetch window =
  `rows.end..rows.end + distance` clamped to total.
- Timestamps come from `ctx.input(|i| i.time)` (f64 seconds) — pass `now` down; never
  call `Instant::now()` mid-closure (frame time must be one consistent clock).
