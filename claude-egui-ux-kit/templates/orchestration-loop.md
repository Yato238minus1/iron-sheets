# Orchestration Loop — run this for EVERY task

The loop is strict on purpose: egui compiles fast, so correctness is cheap if you
check constantly, and immediate-mode UX bugs are state-machine bugs that review
catches better than hope.

```
┌─────────────────────────────────────────────────────────────────┐
│ 0. LOAD   Read the task card + every referenced file completely │
│           (reference file, spec IDs, API notes if new APIs).    │
│ 1. PLAN   State the plan in ≤ 6 bullets: files to create/edit,  │
│           state machines to add, route arms to wire.            │
│ 2. COPY   Port the reference implementation; keep the comments  │
│           that tie behavior to rule numbers (P-xx). Adapt names │
│           to the project; do not redesign the pattern.          │
│ 3. WIRE   Attach to the request registry + HUD + toasts; add    │
│           the route arm(s) and repaint-policy additions.        │
│ 4. CHECK  cargo check → fix → repeat until 0 errors 0 warnings. │
│           THEN cargo clippy, cargo test.                        │
│ 5. SELF-REVIEW  Re-read your diff against:                      │
│           - the card's requirement IDs (is each demonstrable?)  │
│           - docs/01 rules (300 ms gate? rollback? dedup? …)     │
│           - checklists/pr-checklist.md (all boxes)              │
│           - CLAUDE.md laws (blocking? repaint? local-first?)    │
│ 6. LOG    Append to UX-IMPLEMENTATION-LOG.md: task ID, files,   │
│           requirement IDs closed, check results, measurable     │
│           before/after. Mark card done.                         │
│ 7. REPORT Output a ≤ 10-line summary: what the user can now     │
│           feel, what gate proved it, any follow-ups.            │
└─────────────────────────────────────────────────────────────────┘
```

## Rules inside the loop

- **Never** mark a card done with failing checks or missing demo path.
- **Blocked ≠ done.** If blocked (missing info, conflicting constraint), mark
  `blocked` with the exact question, and pick the next independent task instead of
  idling.
- **Re-work rule:** if self-review finds a spec violation, fix it in the same task —
  do not defer known violations.
- **Subagents (if available):** only independent P2 pattern tasks run in parallel
  (e.g. T2.4 lazy ∥ T2.6 offline). Foundation tasks (P1) and anything touching
  `main.rs` routing are sequential to avoid merge conflicts. The orchestrator always
  runs steps 4–7 itself on merged results.
- **One clock:** timestamps come from `ctx.input(|i| i.time)`; never `Instant::now()`
  mid-frame.
