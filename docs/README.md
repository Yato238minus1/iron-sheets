# docs

| Folder / file | What it is | Kept current? |
|-|-|-|
| `plans/` | forward-looking plans, cut into slices | yes: status line and a `Status` column per slice table |
| `issues/` | known limits and unstated contracts of the code, one file per root cause | yes: a fixed issue is deleted |
| `adr/` | decisions and why (`Status: accepted`) | yes: changed with the decision |
| `notes/` | dated research, measurements, reviews | never updated; open TODOs move to `issues/` |
| `guide.md`, `features.md`, `extensions.md`, `optional-syntaxes.md` | how things work today | yes |

## Status vocabulary

Issues: one line right after the `Where:` line(s).

- `Status: open` - can be done now; UI-thread and frame-time costs count as open (AGENTS.md rule).
- `Status: deferred (<trigger>)` - done only when the trigger happens (`when asked`, `if reported`).
- `Status: needs-user` - waits on a decision by the user.
- `Status: needs-hardware` - needs a machine or setup the agents lack (Windows, a screen reader, native windows).
- `Status: contract` - an unstated contract of the code, not a defect.

A file with several limits (`*-shortcuts.md`, and any issue that tags one bullet) tags each Problem bullet:
`- [open] ...`, `- [deferred: when asked] ...`, `- [needs-user] ...`, `- [needs-hardware] ...`; its `Status:` line is the
most urgent tag (open, needs-user, needs-hardware, deferred). There is no `fixed`: fixing an issue deletes its file, or
its bullet and the matching Fix bullet.

Plans: line 3 is `Status YYYY-MM-DD: done | partial | not started | closed` and at most one sentence. Slice tables carry
a `Status` column: `done`, `open`, `dropped`, `needs-user` or `needs-hardware`. Update both in the commit that lands a
slice.

## What is open

```sh
scripts/open-work.py            # open issues by status and crate, then unfinished plans and slices
scripts/open-work.py --count    # one line per status
scripts/open-work.py --check    # fails when a status line or bullet tag is missing or invalid (run before committing)
```
