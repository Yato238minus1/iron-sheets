# PR / Task Checklist — definition of done (run after EVERY task)

Mark each item; the task is done only when all relevant boxes pass. Paste the filled
list into `UX-IMPLEMENTATION-LOG.md` under the task entry.

## Build & correctness
- [ ] `cargo check` — 0 errors, **0 warnings**
- [ ] `cargo clippy` — no new warnings
- [ ] `cargo test` — passes (add a test for any new pure logic: cache TTL, routing, rollback)
- [ ] `cargo build --release` — succeeds

## Immediate-mode discipline
- [ ] No blocking calls (`sleep`, I/O, heavy loops) anywhere reachable from `App::ui`
- [ ] New async work goes through the request registry (Tag → Completed → route) — no
      callbacks, no `Arc<Mutex<App>>`, no widget access from other threads
- [ ] Repaint policy respected: `request_repaint` only while pending/animating
- [ ] Per-frame side-effect-free reads (cache `peek`, not counted reads)

## API discipline
- [ ] Every egui API used is either in `docs/04-egui-037-api-notes.md` or was verified
      against the pinned version's source (note how, if new)
- [ ] No code copied from pre-0.37 tutorials without re-verification

## UX spec conformance
- [ ] Requirement IDs this task closes are demonstrable in the UI (not just coded)
- [ ] Any state introduced has all its designed states implemented (idle/waiting/
      ready/empty/error) — no `unimplemented!`, no placeholder text

## Code quality
- [ ] New state machines are enums, not boolean soup
- [ ] Copy-from-reference code keeps its comments tying behavior to rule numbers
- [ ] No new dependencies beyond the task card's list (justify any exception)
- [ ] Scaffolding/debug code from the task removed before done

## Evidence
- [ ] Log entry appended: what changed, files, requirement IDs closed, check results
- [ ] Before/after noted for anything measurable (frame ms, hit ratio, latency saved)
