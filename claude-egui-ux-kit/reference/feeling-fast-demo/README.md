# Feeling Fast — egui perceived-performance playground

A working egui/eframe app that adapts the *perceived-performance* patterns from the
"Feeling Fast" report (skeleton UI, immediate feedback / optimistic UI, caching with
stale-while-revalidate, lazy loading, prefetching, offline-first, motion timing,
metrics) to **egui on Rust**.

egui is immediate-mode: `update()` runs every frame, and the UI is a function of the
state in your app struct. That makes every pattern from the report a small, readable
state machine — this repo shows each one, annotated with its report section.

## Run it

```bash
cargo run --release
```

(verified with `cargo check` on rustc 1.100; needs a display to actually open a window —
on a headless box use `cargo check` / `cargo build` only.)

## The layout

| Area | What it is |
|---|---|
| Simulator bar (top) | latency / jitter / packet-loss sliders + offline toggle. The app cannot remove the RTT — it can only decide what you see while it elapses. |
| HUD strip (bottom) | fps, frame time, p75 latency, cache-hit ratio, jank events — painted in the same closure as everything else (chapter 5). |
| Tabs | one pattern per tab, each labeled with its report section. |

## Report → egui mapping

| Report section | egui adaptation | Where |
|---|---|---|
| **3.1 Skeleton UI** | Paint gray placeholders mirroring the final row geometry while a request is pending. Reveal after 300 ms, shimmer once per 1.6 s, cross-fade 200 ms. Skeleton vs spinner vs blank switch to *feel* the difference. | `src/tabs/skeleton.rs`, `src/skel.rs` |
| **3.2 Immediate feedback + optimistic UI** | Like applies to local state on the click frame; the write fires with an idempotency key (the request id); success reconciles, failure rolls back with a toast + retry. Messages send optimistically and queue while offline. | `src/tabs/optimistic.rs` |
| **3.3 Lazy loading** | `ScrollArea::show_rows` = free windowing over 10,000 rows. Simulated per-row decode with shimmer until materialized; prefetch-distance slider. | `src/tabs/lazy.rs` |
| **3.4 Caching + SWR** | `SwrCache` renders from cache on frame 1; revalidation spawns *after* the paint decision; fresh generation swaps in silently ("updated" flash); TTL drives only the badge. Mount runs once per navigation — never per frame. | `src/cache.rs`, `src/tabs/swr.rs` |
| **3.5 Prefetching** | Hover a route for 150 ms → fetch starts before the click. Open: prefetch hit = 0 ms, in-flight = partial wait, cold = full latency. A log records what every navigation cost. | `src/tabs/prefetch.rs` |
| **3.6 Offline-first** | Local state is the source of truth. Writes spawned offline are held in `Net::held` (the outbox) and drain on reconnect; reads fail honestly. | `src/tabs/offline.rs`, `src/net.rs` |
| **3.7 Motion** | egui has no implicit animation timeline — motion is your own easing per frame: `skel::ease` (exponential approach), the shimmer sweep, the veil cross-fade. Keep it 100–400 ms; never block the frame. | `src/skel.rs` |
| **4 Architecture: fast by default** | Immediate-mode = one closure per frame; `Metrics tab → "Freeze the UI thread for 200 ms"` lets you *feel* why `update()` must never block. | `src/tabs/metrics.rs` |
| **5 Metrics** | fps / frame-ms / p75 latency / cache-hit ratio / jank counter; frame-time sparkline with the 16.7 ms budget line. | `src/hud.rs`, `src/tabs/metrics.rs` |

## The fake network (`src/net.rs`)

Frame-driven, thread-free and deterministic (xorshift): requests carry a completion
deadline; `Net::poll(now)` (called once per frame) returns everything that finished.
Writes spawned offline sit in the outbox and start counting when connectivity returns.

In production, swap `Net` for worker threads or tokio tasks that push results into a
`std::sync::mpsc` channel — the UI code above stays exactly the same:

```rust
// once per frame, in App::update:
while let Ok(result) = self.rx.try_recv() {
    self.route(result, now);
}
```

The lesson transfers 1:1: **the UI renders from local state first and reconciles when
the network answers** — optimistic UI, stale-while-revalidate and offline-first are all
that same loop.

## Things to try

1. Latency slider → 3000 ms, Skeleton tab → *Load feed*. Switch treatment to spinner, repeat.
2. Optimistic tab → enable *fail next write* → click a like → watch the rollback + toast.
3. SWR tab → *Navigate away* → *Back to profile* → instant render, then the silent swap.
4. Lazy tab → decode 400 ms + prefetch 0 → scroll fast; then prefetch 12 → scroll again.
5. Prefetch tab → hover a route ~150 ms before clicking; compare with a cold route.
6. Offline toggle → send messages / write notes → back online → watch the outbox drain.
7. Metrics tab → *Freeze the UI thread for 200 ms* → watch the HUD spike and jank tick.
