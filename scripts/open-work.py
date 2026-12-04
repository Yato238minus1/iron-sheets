#!/usr/bin/env python3
"""Open work from docs/issues and docs/plans (the status convention is in docs/README.md).

usage: scripts/open-work.py              list open work: issues by status and crate, then unfinished plans and slices
       scripts/open-work.py --check      exit 1 when an issue has no valid `Status:` line after `Where:`, a plan has no
                                         valid status on line 3, a slice row has an unknown Status, or a Problem bullet
                                         that needs a tag has none
       scripts/open-work.py --count      one line per status
       scripts/open-work.py --self-test  run the parser checks only

An issue counts once by its `Status:` line, or once per tagged Problem bullet (`- [open] ...`) when it has tagged bullets.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ORDER = ["open", "needs-user", "needs-hardware", "deferred", "contract"]
CRATES = ["core", "md", "appcore", "ui", "app", "typst", "symrec"]
SLICE_STATES = {"done", "open", "dropped", "needs-user", "needs-hardware"}
STATUS = re.compile(r"Status: (open|needs-user|needs-hardware|contract|deferred \(.+\))$")
TAG = re.compile(r"- \[(open|needs-user|needs-hardware|contract|deferred: [^\]]+)\] (.*)")
PLAN = re.compile(r"Status \d{4}-\d{2}-\d{2}: (done|partial|not started|closed)\b(.*)")


def kind(status):
    return "deferred" if status.startswith("deferred") else status


def why(status):
    """The trigger of a deferred status, `(when asked)`, else empty."""
    m = re.match(r"deferred(?: \((.+)\)|: (.+))", status)
    return f" ({m.group(1) or m.group(2)})" if m else ""


def section(lines, heading):
    start = lines.index(heading) + 1 if heading in lines else len(lines)
    return lines[start:next((i for i in range(start, len(lines)) if lines[i].startswith("## ")), len(lines))]


def issue(name, text):
    """(title, [(status, bullet text or "")], [errors]) of one issue file.

    The `Status:` line is the line after the `Where:` paragraph. Problem bullets are tagged in a *-shortcuts.md file and
    in any file that tags one of them; the `Status:` line then names the most urgent tag."""
    lines = text.splitlines()
    title = lines[0].removeprefix("# ") if lines else name
    w = next((i for i, l in enumerate(lines) if l.startswith("Where:")), len(lines))
    while w + 1 < len(lines) and lines[w + 1].strip() and not lines[w + 1].startswith("Status"):
        w += 1
    m = STATUS.match(lines[w + 1]) if w + 1 < len(lines) else None
    status = m.group(1) if m else None
    errors = [] if m else [f"{name}: the line after `Where:` must be `Status: {' | '.join(ORDER[:-2])} | "
                           f"deferred (<trigger>) | contract`"]
    bullets = [l for l in section(lines, "## Problem") if l.startswith("- ")]
    tagged = [(t.group(1), t.group(2)) for l in bullets if (t := TAG.match(l))]
    if tagged or name.endswith("-shortcuts.md"):
        errors += [f"{name}: bullet without a status tag: {l[:60]}" for l in bullets if not TAG.match(l)]
    if tagged and status and kind(status) != min((kind(t) for t, _ in tagged), key=ORDER.index):
        errors.append(f"{name}: `Status: {status}` is not the most urgent bullet tag")
    return title, tagged or ([(status, "")] if status else []), errors


def tables(lines):
    """Rows of every table with a Status column, as (first cell, second cell, status).

    The column is counted from the right, so a `|` inside a cell before it (`[[a|b]]`) does not shift it. Tables in
    code fences are skipped."""
    rows, col, fence = [], None, False
    for l in lines:
        fence ^= l.startswith("```")
        cells = [c.strip() for c in l.strip().strip("|").split("|")] if l.startswith("|") and not fence else None
        if cells is None:
            col = None
        elif col is None and "Status" in cells:
            col = cells.index("Status") - len(cells)
        elif col is not None and not set(l) <= set("|-: "):
            rows.append((cells[0].strip("*").strip(), cells[1] if len(cells) > 1 else "",
                         cells[col] if len(cells) >= -col else ""))
    return rows


def plan(name, text):
    """(status, rest of the status sentence, slice rows, [errors]) of one plan file."""
    lines = text.splitlines()
    m = PLAN.match(lines[2]) if len(lines) > 2 else None
    errors = [] if m else [f"{name}: line 3 must be `Status YYYY-MM-DD: done | partial | not started | closed`"]
    rows = tables(lines)
    errors += [f"{name}: slice {r[0]} has Status `{r[2]}` (one of {', '.join(sorted(SLICE_STATES))})"
               for r in rows if r[2] not in SLICE_STATES]
    return (m.group(1), m.group(2).strip(), rows, errors) if m else (None, "", rows, errors)


def short(s, n=150):
    return s if len(s) <= n else s[:n - 3] + "..."


def selftest():
    t, items, err = issue("ui-x-shortcuts.md", "# T\n\nWhere: `a`\nStatus: open\n\n## Problem\n- [open] a\n- [deferred: if asked] b\n"
                          "  more\n\n## Fix\n- c\n")
    assert (t, items, err) == ("T", [("open", "a"), ("deferred: if asked", "b")], []), (t, items, err)
    assert issue("ui-x-shortcuts.md", "# T\n\nWhere: a\nStatus: open\n\n## Problem\n- a\n")[2], "untagged bullet"
    assert issue("ui-x.md", "# T\n\nWhere: a\n\n## Problem\nx\n")[2], "missing status"
    assert issue("ui-x.md", "# T\n\nWhere: a\nStatus: fixed\n")[2], "invalid status"
    assert issue("ui-x.md", "# T\n\nWhere: a\nb\nStatus: deferred (when asked)\n")[1] == [("deferred (when asked)", "")]
    assert why("deferred (when asked)") == why("deferred: when asked") == " (when asked)" and why("open") == ""
    p = "# P\n\nStatus 2026-12-02: partial. S2 open.\n\n| # | Slice | Status |\n|-|-|-|\n| **S1** | a | done |\n| S2 | b | open |\n\nx\n"
    assert plan("p.md", p) == ("partial", ". S2 open.", [("S1", "a", "done"), ("S2", "b", "open")], [])
    assert plan("p.md", p.replace("| open |", "| later |"))[3], "unknown slice status"
    assert plan("p.md", "# P\n\nStatus: done\n")[3], "plan status format"
    assert tables(["| A | B |", "|-|-|", "| x | y |"]) == [], "table without Status column"
    assert tables(["| # | T | Status |", "|-|-|-|", "| E1 | `[[a|b]]` | done |"])[0][2] == "done", "pipe in a cell"
    assert tables(["| # | Status | N |", "|:-|:-:|-:|", "| a |"]) == [("a", "", "")], "aligned separator, short row"
    assert tables(["```", "| # | Status |", "|-|-|", "| a | b |", "```"]) == [], "table in a code fence"
    assert issue("ui-x.md", "# T\n\nStatus: open\nWhere: a\n")[2], "status above Where"
    assert issue("ui-x.md", "# T\n\nWhere: a\nStatus: open\n\n## Problem\n- [open] a\n- b\n")[2], "mixed tags"
    assert issue("ui-x.md", "# T\n\nWhere: a\nStatus: deferred (x)\n\n## Problem\n- [open] a\n")[2], "not most urgent"


def collect():
    issues, plans, errors = [], [], []
    for f in sorted((ROOT / "docs" / "issues").glob("*.md")):
        title, items, err = issue(f.name, f.read_text(encoding="utf-8"))
        issues += [(st, f.name.split("-")[0], f"docs/issues/{f.name}", title, text) for st, text in items]
        errors += err
    for f in sorted((ROOT / "docs" / "plans").glob("*.md")):
        st, rest, rows, err = plan(f.name, f.read_text(encoding="utf-8"))
        plans.append((f"docs/plans/{f.name}", st, rest, rows))
        errors += err
    return issues, plans, errors


def main(args):
    selftest()
    if args not in ([], ["--check"], ["--count"], ["--self-test"]):
        print(__doc__)
        return 2
    if args[:1] == ["--self-test"]:
        print("self-test ok")
        return 0
    issues, plans, errors = collect()
    if args[:1] == ["--check"]:
        for e in errors:
            print(e)
        if not errors:
            print(f"docs status: {len(issues)} issue entries, {len(plans)} plans, all tagged")
        return 1 if errors else 0
    counts = {k: sum(kind(i[0]) == k for i in issues) for k in ORDER}
    open_plans = [p for p in plans if p[1] not in ("done", "closed")]
    open_rows = [(p[0], r) for p in plans for r in p[3] if r[2] not in ("done", "dropped")]
    if args[:1] == ["--count"]:
        for k in ORDER:
            print(f"{k} {counts[k]}")
        print(f"plans-unfinished {len(open_plans)}")
        print(f"slices-not-done {len(open_rows)}")
        return 0
    rank = lambda i: (CRATES.index(i[1]) if i[1] in CRATES else len(CRATES), i[2])
    for k in ORDER[:-1]:
        print(f"== {k} ({counts[k]})")
        last = None
        for st, crate, path, title, text in sorted((i for i in issues if kind(i[0]) == k), key=rank):
            if path != last:
                print(short(f"  {crate:8} {path}: {title}") + ("" if text else why(st)))
            if text:
                print(short(f"{'':11}- {text}") + why(st))
            last = path
    print(f"== contract ({counts['contract']}, not listed)")
    print(f"== plans ({len(open_plans)} unfinished, {len(open_rows)} slices not done)")
    for path, st, rest, rows in plans:
        if st not in ("done", "closed"):
            print(short(f"  {path}: {st}{rest}"))
        for sid, text, sst in rows:
            if sst not in ("done", "dropped"):
                print(short(f"{'':11}{sid} [{sst}]: {text}"))
    for e in errors:
        print(f"!! {e}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
