# Task Card — <T-x.y · short title>

> Copy this file per task. Statuses: `planned → in-progress → blocked → done`.
> A card moves to `done` only when its Gate passes and `checklists/pr-checklist.md`
> is filled in.

## Card

| Field | Value |
|---|---|
| ID | T2.3 |
| Title | Cache + SWR on profile and feed screens |
| Phase | P2 |
| Closes requirements | P-07, P-17, G-09, G-10 |
| Depends on | T1.4 (request registry), T1.2 (HUD for hit ratio) |
| Reference files | `reference/feeling-fast-demo/src/cache.rs`, `src/tabs/swr.rs` |
| Files to touch | `src/cache.rs` (new), `src/tabs/profile.rs`, `src/tabs/feed.rs`, `src/main.rs` (route arms) |
| Status | planned |

## Goal (one paragraph)

What the user will be able to feel when this is done, stated as behavior:
"Revisiting the profile paints it on the first frame from cache; a background
revalidation swaps in newer data silently with an 'updated' cue; stale shows as a
badge, never as a wait; only one fetch per key is ever in flight."

## Steps

1. …
2. …
3. …

## Out of scope

What this task deliberately does NOT do (so scope creep gets caught early).

## Gate (verification)

- Commands: `cargo check && cargo clippy && cargo test`
- Demo path: the exact clicks to show the behavior (e.g. "Navigate away → Back →
  observe frame-1 render → watch revalidate badge → set loss 100% → revalidate
  fails → stale feed stays")
- Measurable: HUD hit ratio rises after revisit; jank stays 0

## Risks / decisions

- Known trade-offs and choices made (e.g. "TTL default 8 s", "gen = updated_at").
