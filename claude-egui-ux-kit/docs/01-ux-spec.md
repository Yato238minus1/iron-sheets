# 01 · UX Specification — "best UX in an egui project"

This is the contract. Every audit line, task and checklist item references the IDs
below. **P-xx** = perceived performance (the report's core). **G-xx** = general UX
quality. A requirement is either satisfied (with file evidence), N/A (with reason),
or the app is not done.

Foundation — response-time bands (Nielsen / Doherty), the one table everything hangs on:

| Latency | What the user feels | Required response |
|---|---|---|
| 0–100 ms | outcome feels self-caused | never show an indicator |
| 100–400 ms | noticed but tolerable | press states / animations carry it |
| 400 ms–1 s | conversation breaks (Doherty threshold) | skeleton is justified |
| 1–10 s | flow broken | skeleton + honest progress + stay navigable |
| 10 s+ | attention drifts | background task / notification / outbox |

---

## P — Perceived performance

- **P-01 First frame paints something useful.** Every screen decides what to show
  within one frame: cached data → render it; nothing → designed empty state; request
  in flight → skeleton. A blank screen with a lone spinner is a defect.
- **P-02 Skeleton screens follow the rules.** Show only after ~300 ms of waiting;
  geometry mirrors the final content exactly (same row height, avatar position, text
  bar widths) so arrival causes zero layout shift; shimmer sweeps calmly (one cycle
  ≈ 1.6 s, low-contrast); on arrival cross-fade content over ~200 ms, don't pop.
- **P-03 Spinners are the last resort.** A spinner may appear only where a skeleton
  cannot mirror the outcome (unknown-size operations, in-app actions like "syncing
  now"). It must state what is happening in words.
- **P-04 Zero layout shift.** Content arrival, badge insertion and image decode never
  move existing elements. Reserve space before data exists.
- **P-05 Optimistic UI on all writes.** Like/submit/save mutates local state on the
  click frame; the request fires with an **idempotency key**; success reconciles,
  failure **rolls back visibly** (state restored + toast + retry affordance).
- **P-06 Idempotency.** A retried write can never double-apply (stable request/op id
  per logical operation).
- **P-07 Cache + stale-while-revalidate.** Repeat visits render from cache on frame 1;
  revalidation fires after the paint decision (never blocks it); fresh data swaps in
  silently with a subtle "updated" cue; TTL drives only a badge; never two fetches for
  the same key in flight (dedup).
- **P-08 Lazy loading everywhere it matters.** Lists > ~100 rows use windowing
  (`ScrollArea::show_rows`); heavy row content (images, decode) materializes on/near
  visibility with a prefetch distance (rows beyond the viewport) so shimmer is never
  seen in normal scrolling.
- **P-09 Prefetch on intent.** Navigable content starts loading on hover/press intent
  (~150 ms) before commit; opening prefetched content costs 0 ms; the cost saved is
  measurable (log p75 with/without).
- **P-10 Offline-first.** The app keeps working offline: local state is the source of
  truth; writes queue in an outbox and drain on reconnect with visible per-item state
  (queued → syncing → synced / failed + retry); reads fail honestly — no fake progress.
- **P-11 Honest failure.** Every async path has a designed failure state with a cause
  in words and one-click retry. Silent failure, eternal spinner, or raw error text
  dumps are defects.
- **P-12 Toasts for async outcomes.** Success/failure/rollback surface as small
  auto-dismissing toasts (≈4 s), never modal dialogs, stacked bottom-right.
- **P-13 Motion discipline.** One animation at a time per element, 100–400 ms,
  exponential ease, no per-frame heap allocations, no motion on data updates inside
  tight loops.
- **P-14 Metrics HUD.** The app shows, continuously: fps, frame ms, p75 request
  latency, cache-hit ratio, jank events, in-flight count. Numbers come from real
  instrumentation, not estimates.
- **P-15 Repaint policy.** `ctx.request_repaint()` is called only while requests are
  pending, animations running, or shimmer visible; idle CPU ~0 otherwise.
- **P-16 Frame budget.** No blocking call in `App::ui`; steady-state frame time under
  the refresh budget (16.7 ms @ 60 Hz, 8.3 ms @ 120 Hz); jank counter increments on
  any frame > 50 ms and must stay at 0 in normal use.
- **P-17 Fast warm start.** Restore last UI state (tab, scroll position, drafts) and
  serve previously cached data before any network call on relaunch (persistence via
  `eframe` storage). N/A allowed for apps without state worth persisting.

## G — General UX quality

- **G-01 One visual system.** Colors, spacing and type scale come from a single
  `theme`/`Style` setup (`ctx.set_theme` + `ctx.style_mut_of`); no ad-hoc colors in
  widgets; semantic roles only (ACCENT, OK, WARN, ERROR, MUTED).
- **G-02 Empty states teach.** Each empty list/screen says what it is, why it is
  empty, and offers the next action button.
- **G-03 Errors are actionable.** Error surfaces say what failed, what it means for
  the user's data (nothing lost / queued / rolled back), and what to do next.
- **G-04 Keyboard complete.** Enter submits the focused form, Esc cancels, focus
  lands sensibly after actions; every flow is reachable without the mouse.
- **G-05 No dead buttons.** Buttons show why they are disabled (tooltip/hint) or
  switch to a busy state while their action runs.
- **G-06 Destructive actions are deliberate.** Two-step confirm (inline "click again
  to confirm" or modal) for irreversible operations.
- **G-07 Undo over confirm.** For reversible operations prefer instant action + undo
  toast over nagging confirmations.
- **G-08 Inline validation.** Form inputs validate as you type (or on blur), with the
  problem and fix stated next to the field, never only on submit.
- **G-09 Scroll stability.** Windowing, data swaps and re-layouts keep the user's
  scroll position (use `ScrollArea` scroll-to / preserve offset); no jump on refresh.
- **G-10 Navigation state persists.** Selected tab/route survives navigation and
  restart; returning to a screen restores its state, not a cold rebuild.
- **G-11 Resize-proof.** Panels and rows survive 375 px-wide and ultrawide; text
  wraps; no clipped content; `ScrollArea` handles overflow, tables scroll inside
  their own area.
- **G-12 Legible by default.** Body text ≥ 12 px proportional; hints/labels ≥ 11 px;
  no color-on-color below WCAG-ish contrast (dark text on light fills in light theme).
- **G-13 Semantic status colors.** Success/WARN/ERROR/neutral use the same colors
  everywhere (dots, badges, toasts). A red dot always means the same thing.
- **G-14 No fake content.** No placeholder text (`TODO`, `XXX`, `Lorem`), no fake
  numbers, no hidden features. Sample/demo data only behind an explicit demo flag.
- **G-15 Feedback within 100 ms on every click.** Every clickable thing responds
  immediately: hover state, active fill, or a state change on the same frame.

## How to verify

Per requirement: point at the code that implements it + the UI path that demonstrates
it. Where the spec says "measurable" (P-09, P-14, P-16), the number must be visible
in the app's own HUD or a debug log. The audit in Phase 1 and the review in Phase 4
use exactly these IDs — nothing passes on vibes.
