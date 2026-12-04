# 02 · egui Pattern Library (all snippets compile-verified on egui 0.37)

Every snippet below is extracted from `reference/feeling-fast-demo/` (cargo check
clean, binary linked, rustc 1.100). Prefer **copying the reference file** over
re-typing; snippets show the shape. Pair each pattern with its requirement IDs
from `01-ux-spec.md`.

---

## 1 · Skeleton UI — P-02, P-04
egui has no widget tree: a skeleton is simply what you *paint* while data is absent.
Key trick: skeleton geometry **mirrors** the real row (`tabs/mod.rs::render_post_row`
vs `skel.rs::skel_post_row`) — zero layout shift on arrival.

```rust
// skel.rs — shimmer: base tone breathes toward white once per 1.6 s
pub fn shimmer(t: f64, period_s: f64) -> Color32 {
    let s = ((t / period_s) * std::f64::consts::TAU).sin() * 0.5 + 0.5;
    let k = 0.22 * s as f32;
    Color32::from_rgb(mix(SKEL.r(), k), mix(SKEL.g(), k), mix(SKEL.b(), k))
}

// gated reveal — the 300 ms rule lives in the caller:
if let Some((_, started)) = me.pending {
    if now - started > 0.3 {
        for _ in 0..4 { skel::skel_post_row(ui, now); }   // mirrors real rows
    }
    return;
}
// on arrival: skel::veil(ui, alpha) fades BG over fresh content for ~200 ms
```

Copy from: `skel.rs`, `tabs/skeleton.rs`.

## 2 · Optimistic UI — P-05, P-06
Mutate state on the click frame, fire the write, reconcile by request id. The
rollback payload is captured in `pending`, not reconstructed.

```rust
// on click (tabs/optimistic.rs)
let (prev, prev_liked) = (item.post.likes, item.liked);
item.liked = !item.liked;
item.post.likes = if item.liked { prev + 1 } else { prev.saturating_sub(1) };
let id = net.spawn(now, Tag::Like { idx, prev });       // id = idempotency key
item.pending = Some((id, prev, prev_liked));

// on completion (routed in App)
if ok { /* server matched local truth — nothing to repaint */ }
else { item.post.likes = prev; item.liked = prev_liked; /* + toast + retry */ }
```

Copy from: `tabs/optimistic.rs`, `net.rs` (`Tag`, `Completed`).

## 3 · Cache + stale-while-revalidate — P-07, P-17
Render-path reads have no side effects (`peek` — safe every frame); counters are
mount-scoped; revalidation fires once per mount, never per frame.

```rust
// cache.rs
pub fn peek(&self, key: &'static str) -> Option<&Entry> { self.map.get(key) }
pub fn put(&mut self, key, gen, fetched_at) -> usize { /* returns replaced gen */ }

// mount decision — runs ONCE per navigation (needs_mount flag), not per frame:
if let Some(entry) = cache.peek(key) {           // hit: paint now
    cache.record(true);
    me.inflight = Some(net.spawn(now, Tag::ProfileFetch));   // revalidate after paint
} else {                                          // miss: skeleton, this fetch is the truth
    cache.record(false);
    me.inflight = Some(net.spawn(now, Tag::ProfileFetch));
}
```

Copy from: `cache.rs`, `tabs/swr.rs`.

## 4 · Lazy loading — P-08
`ScrollArea::show_rows` gives free windowing (only visible rows are painted).
Materialization (decode) is a per-row state map; the prefetch window registers rows
just beyond the viewport.

```rust
egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW_H, TOTAL, |ui, rows| {
    let hi = (rows.end + me.prefetch_rows).min(TOTAL);
    for i in rows.clone().chain(rows.end..hi) {            // viewport + prefetch distance
        let m = me.mat.entry(i).or_insert(Mat { born: now, decode_ms: me.decode_ms, ready: false });
        if !m.ready && now - m.born >= m.decode_ms as f64 / 1000.0 { m.ready = true; }
    }
    for i in rows.clone() { /* paint ready rows / shimmer for decoding rows */ }
});
```

Copy from: `tabs/lazy.rs`.

## 5 · Prefetch on intent — P-09
Start the fetch on hover (~150 ms), finish it on click. Opening depends on where the
prefetch was: Done (0 ms) / InFlight (partial) / None (cold).

```rust
if resp.hovered() {
    if state.hover_since.is_none() { state.hover_since = Some(now); }
    else if state.pf.is_none() && now - state.hover_since.unwrap() > 0.15 {
        let id = net.spawn(now, Tag::Prefetch { route: i });
        state.pf = Some(Pf::InFlight(id, now));
    }
} else { state.hover_since = None; }
```

Copy from: `tabs/prefetch.rs` (log what each navigation cost — evidence, not vibes).

## 6 · Offline-first outbox — P-10
Writes spawned offline are held inside the net layer and drain on reconnect; reads
fail instantly (honest). The UI acknowledged the write the frame it happened.

```rust
// net.rs :: spawn()
if self.offline {
    if write { self.held.push(Held { id, tag, gen }); }        // outbox
    else { self.ready.push(Completed { ok: false, .. }); }     // reads fail fast
}
// net.rs :: poll() — on reconnect, held writes start their countdown now
```

Copy from: `tabs/offline.rs`, `net.rs`.

## 7 · Async request registry (the spine) — P-01, P-16
Frame-driven fake network in the reference; **real apps swap only this class** for a
channel drained once per frame. UI code is identical either way.

```rust
// per frame, in App::ui:
for c in self.net.poll(now) { self.route(c, now); }   // route by Tag to owning tab

// production shape (docs/03-architecture.md §2):
while let Ok(result) = self.rx.try_recv() { self.route(result, now); }
```

Copy from: `net.rs` (incl. xorshift sampler for deterministic latency/jitter/loss).

## 8 · Toasts — P-11, P-12
Stacked bottom-right, auto-dismiss ≈4 s with fade, painted over everything.

```rust
egui::Area::new(egui::Id::unique("toasts"))
    .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -46.0))
    .order(egui::Order::Foreground).movable(false)
    .show(ctx, |ui| { /* rect + accent bar + text per toast, alpha by age */ });
```

Copy from: `toasts.rs`.

## 9 · Metrics HUD — P-14, P-16
One bottom strip, painted from the same state as everything else.

```rust
egui::Panel::bottom("hud").default_size(48.0).show(ui, |ui| {
    // fps (ewma), frame ms, p75 latency, cache hit %, in-flight, jank events
});
// jank: if dt > 0.05 { stats.jank += 1 }   // any frame over 50 ms is felt
```

Copy from: `hud.rs`, `tabs/metrics.rs` (frame-time sparkline + bands table).

## 10 · Motion — P-13
No animation timeline exists; motion is per-frame easing you own.

```rust
pub fn ease(current: f32, target: f32, dt: f32, rate: f32) -> f32 {
    current + (target - current) * (1.0 - (-rate * dt.max(0.0)).exp())
}
// store `current` in app state; step it once per frame with input(|i| i.unstable_dt)
```

Copy from: `skel.rs`.

## 11 · General UX widgets — G-02…G-08

```rust
// Badge (status chip) — theme.rs::badge(ui, "STALE", theme::WARN)
// Empty state (G-02): heading + why + next-action button, never bare silence
// Enter submits (G-04):
let field = ui.add(egui::TextEdit::singleline(&mut draft).hint_text("…"));
if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { submit = true; }
// Busy button (G-05): ui.add_enabled(!busy, egui::Button::new("Load")) + badge while busy
// Two-step destructive confirm (G-06): arm with `confirm_until: Option<f64>` timestamp
```

Copy from: `theme.rs`, `tabs/*.rs` (search `add_enabled`, `badge`, `hint`).

## 12 · Repaint policy — P-15

```rust
// end of App::ui:
let animating = !toasts.items.is_empty()
    || net.has_activity()
    || skel.pending.is_some()
    /* …other pending state… */;
if animating { ctx.request_repaint(); }
```

Copy from: `main.rs` (bottom of `App::ui`).
