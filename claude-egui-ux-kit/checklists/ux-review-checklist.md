# UX Review Checklist — the final gate

Run in Phase 4, on the built app (not just the code). Walk **every screen** and mark
each line PASS / FAIL / N-A with a note. Any FAIL blocks the hand-off; fix and re-run
until clean. IDs refer to `docs/01-ux-spec.md`.

## Wait states (per screen)
- [ ] Screen decides within one frame: cache → render, nothing → empty state, waiting → skeleton (P-01)
- [ ] Skeleton appears only after ~300 ms; geometry mirrors final content; no shift on arrival (P-02, P-04)
- [ ] No lone spinner screens; spinners, if any, say what is happening (P-03)
- [ ] Empty states explain why + offer next action (G-02)
- [ ] At 3 s of latency the screen is still navigable (back/tabs work) (band table)

## Writes & feedback
- [ ] Every write applies locally on the click frame; UI responds < 100 ms (P-05, G-15)
- [ ] Forced failure: state rolls back visibly + toast + retry (P-05, P-11)
- [ ] Rapid double-click cannot double-apply (stable op id) (P-06)
- [ ] Busy buttons show why they are disabled or show a busy state (G-05)
- [ ] Destructive actions are two-step; reversible ones offer undo (G-06, G-07)

## Cache & navigation
- [ ] Repeat visit paints from cache on frame 1; badge shows fresh/stale (P-07)
- [ ] Revalidation never blocks rendering; dedup: one fetch per key (P-07)
- [ ] Fresh data swaps silently with a subtle cue (P-07)
- [ ] Scroll position survives refresh/swap; tab/route state persists (G-09, G-10)

## Lists & content
- [ ] Long lists use windowing; frame time stable while fling-scrolling 10k rows (P-08, P-16)
- [ ] Heavy rows materialize near-viewport with prefetch distance; no shimmer seen in normal scroll (P-08)
- [ ] Prefetch on intent fires ~150 ms into hover; prefetch-hit opens at 0 ms; savings logged (P-09)

## Offline
- [ ] Offline: app keeps working; writes queue with visible per-item state (P-10)
- [ ] Reconnect: outbox drains automatically; failures retry-able (P-10)
- [ ] Reads offline fail honestly — no fake progress (P-10)

## Errors
- [ ] Every async failure has a named cause + retry in the UI (P-11, G-03)
- [ ] No `TODO/XXX/Lorem/unimplemented` anywhere; no fake data in shipped UI (G-14)

## Motion & feel
- [ ] Transitions 100–400 ms, eased, one per element; no jank added (P-13)
- [ ] Freezing the UI thread for 200 ms (debug hook) is the ONLY source of jank; normal use shows jank = 0 (P-16)

## Metrics & hygiene
- [ ] HUD shows fps / frame ms / p75 / cache-hit / jank / in-flight (P-14)
- [ ] Idle app repaints ~0 times/s (repaint policy) (P-15)
- [ ] `cargo check`, `cargo clippy`, `cargo test`, `cargo build --release` all clean
- [ ] `checklists/pr-checklist.md` passed for every task in the log

## Keyboard & layout
- [ ] Flows completable mouse-free; Enter submits, Esc cancels (G-04)
- [ ] ~400 px wide: nothing clipped; ultrawide: no absurd stretching (G-11)
- [ ] Body text ≥ 12 px, hints ≥ 11 px, semantic colors consistent (G-12, G-13)

**Verdict format** (append to `UX-IMPLEMENTATION-LOG.md`):

```
## UX review <date> — <PASS | FAIL (n)>
- <screen>: <n> PASS / <n> FAIL / <n> N-A
- FAILs: <ID — note — assigned task>
```
