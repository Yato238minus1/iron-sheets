# 05 · Task Plan — phased orchestration

Adapt this to the target repo in Phase 2 (one `templates/task-template.md` card per
task). Order matters: P1 is the foundation everything else depends on. Each card
lists the requirement IDs it closes (see `01-ux-spec.md`), the reference files to
copy, and the verification gate. A task is done only when its gate passes.

## P0 — Baseline (read-only + build hygiene)

**T0.1 · Pin and verify the toolchain**
- Pin egui/eframe versions in `Cargo.toml`; run `cargo check` and record output.
- If the pinned version is not 0.37, re-verify `docs/04-egui-037-api-notes.md` §1/§2
  against that version and write the delta into the implementation log.
- Closes: — | Gate: `cargo check` clean before any change.

**T0.2 · Screen inventory**
- List every screen/route, its data reads/writes, and current wait/failure handling.
- Closes: — | Gate: inventory table exists (feeds Phase 1 audit).

## P1 — Foundation (screen-agnostic services; sequential)

**T1.1 · Theme + Style** *(G-01, G-12, G-13)*
- Copy `reference/feeling-fast-demo/src/theme.rs`. Define semantic palette
  (ACCENT/OK/WARN/ERROR/MUTED/…), apply via `ctx.set_theme` + `ctx.style_mut_of`
  in the app constructor. No ad-hoc colors elsewhere afterwards.
- Gate: `cargo check`; grep finds no raw `Color32::from_rgb` outside `theme.rs`.

**T1.2 · Metrics HUD + Stats** *(P-14, P-16)*
- Copy `hud.rs` (Stats: fps ewma, frame history, p75, jank) and wire the bottom
  `egui::Panel::bottom` strip into the app root.
- Gate: HUD renders; jank counter exists; frame ms matches refresh budget.

**T1.3 · Toasts** *(P-11, P-12)*
- Copy `toasts.rs`; hook into app root (painted last, above panels).
- Gate: a test toast shows and auto-dismisses ≈4 s.

**T1.4 · Request registry (net engine)** *(P-01, P-05, P-16 — the spine)*
- Copy `net.rs` (frame-driven) **or** the `mpsc` variant from `docs/03-architecture.md`
  §2 if the project already has threads/tokio. Define the project's `Tag` enum from
  the T0.2 inventory (one variant per read/write operation). Route completions in
  `App::ui`.
- Gate: one real (or simulated) request round-trips through spawn → poll/rx → route
  with a log line; zero blocking calls in `ui()` (grep for `sleep`, I/O).

**T1.5 · Repaint policy** *(P-15)*
- Copy the end-of-`ui()` pattern from `main.rs`: repaint only while pending/animating.
- Gate: idle CPU ≈ 0 (observe with the HUD fps flatlining to 0 repaints or via top).

## P2 — Core patterns (screen sweep; parallelizable after T1)

**T2.1 · Designed wait states on every screen** *(P-01, P-02, P-03, P-04, G-02)*
- Copy `skel.rs` + per-screen skeleton twins (`tabs/mod.rs::render_post_row` ↔
  `skel_post_row`). Implement the 300 ms gate / 1.6 s shimmer / 200 ms veil per
  screen; add designed empty states.
- Gate: every screen has idle / waiting / ready / empty / error states; no blank
  screens; no layout shift on arrival (compare before/after screenshots).

**T2.2 · Optimistic writes** *(P-05, P-06, G-15)*
- For each write op: local mutation on click frame → `net.spawn(Tag::…)` with
  stable op id → reconcile/rollback handler + toast + retry (copy
  `tabs/optimistic.rs`).
- Gate: failure path demonstrated (loss slider / forced failure): state restored,
  toast shown, retry works, no double-apply on repeat clicks.

**T2.3 · Cache + SWR** *(P-07, P-17, G-09, G-10)*
- Copy `cache.rs`; wrap every expensive read; mount-once logic (`needs_mount` flag);
  TTL badge; silent swap + "updated" cue; scroll position preserved on swap.
- Gate: repeat visit renders on frame 1 (HUD hit ratio rises); revalidate dedup
  holds (one in-flight per key).

**T2.4 · Lazy lists** *(P-08)*
- Any list > ~100 rows moves to `ScrollArea::show_rows`; heavy row content gets a
  materialization map + prefetch distance (copy `tabs/lazy.rs`).
- Gate: scrolling a 10k-row list shows no shimmer in normal use; frame ms stable.

**T2.5 · Prefetch on intent** *(P-09)*
- Hover-intent (~150 ms) prefetch for navigable content; prefetch-hit = 0 ms wait;
  log per-navigation cost (copy `tabs/prefetch.rs`).
- Gate: log shows prefetch hits saving ≈ full latency on repeat navigations.

**T2.6 · Offline-first** *(P-10)*
- Outbox behavior for writes (`net.rs` held + drain); per-item status dots; honest
  read failures (copy `tabs/offline.rs`).
- Gate: go offline → write → badge "queued" → back online → auto-drain → "synced".

## P3 — Polish

**T3.1 · Motion pass** *(P-13)* — easing on transitions (`skel::ease`), 100–400 ms,
one animation per element; no per-frame allocations. Gate: no jank added (HUD).
**T3.2 · Keyboard & focus** *(G-04)* — Enter/Esc on all forms; focus after actions.
Gate: complete a flow mouse-free.
**T3.3 · Error/empty sweep** *(P-11, G-02, G-03, G-14)* — every failure state named
in words + retry; grep the tree for `TODO|XXX|Lorem|unimplemented` and clear.
**T3.4 · Resize & legibility** *(G-11, G-12)* — test at ~400 px and ultrawide;
wrapped rows, no clipping, hints ≥ 11 px. Gate: no clipped content at extremes.

## P4 — Verification & hand-off

**T4.1 · Full audit** — re-run the Phase 1 audit table; every ID satisfied or N/A
with reason. Gate: `checklists/ux-review-checklist.md` passes end-to-end.
**T4.2 · Measure** — HUD numbers: frame ms at budget, jank 0, p75 with/without
prefetch, cache-hit ratio. Gate: numbers recorded in the log.
**T4.3 · Hand-off report** — before/after table per requirement ID, implementation
log, "how to extend" note, deliberate follow-ups. Gate: all four artifacts exist.
