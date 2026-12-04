#!/usr/bin/env python3
"""Ratchet lint: no comments in Rust code under crates/ (decisions go to docs/adr/, known limits to docs/issues/).

usage: scripts/check-comments.py                    fail if a file has more comment lines than scripts/comment-baseline.txt
       scripts/check-comments.py --update           lower the baseline to the current counts (never raises it)
       scripts/check-comments.py --list [path...]   print every comment line (path:line: text)
       scripts/check-comments.py --same-code [rev]  fail unless the code without comments equals the code at rev (HEAD)

`// SAFETY:` comments are exempt, and so is any `//` line right below one (its continuation).
--same-code ignores whitespace outside strings and rustfmt's trailing commas before `}`. Exit 1 on a regression or when the baseline is higher than the code.
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASELINE = ROOT / "scripts" / "comment-baseline.txt"
STRING = re.compile(r'[bc]?r(#*)"|[bc]?"')


def scan(src):
    """(comment spans, string literal spans) as (start, end) offsets."""
    spans, strings, i, n = [], [], 0, len(src)
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            end = src.find("\n", i)
            end = n if end < 0 else end
            spans.append((i, end))
            i = end
        elif src.startswith("/*", i):
            start, depth, i = i, 1, i + 2
            while i < n and depth:
                if src.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif src.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
            spans.append((start, i))
        elif (m := STRING.match(src, i)) and (c == '"' or i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            raw, close, j = m.group(1) is not None, '"' + (m.group(1) or ""), m.end()
            while j < n and not src.startswith(close, j):
                j += 2 if src[j] == "\\" and not raw else 1
            strings.append((i, j + len(close)))
            i = j + len(close)
        elif c == "'" and i + 1 < n and src[i + 1] == "\\":
            end = src.find("'", i + 3)
            i = n if end < 0 else end + 1
        elif c == "'" and i + 2 < n and src[i + 2] == "'":
            i += 3
        else:
            i += 1
    return spans, strings


def comment_spans(src):
    kept, safety_end = [], None
    for a, b in scan(src)[0]:
        line_comment = src.startswith("//", a) and not src.startswith(("///", "//!"), a)
        if src.startswith("// SAFETY:", a) or (line_comment and safety_end is not None and src[safety_end:a].strip() == ""
                                               and src.count("\n", safety_end, a) == 1):
            safety_end = b
        else:
            kept.append((a, b))
            safety_end = None
    return kept


def comment_lines(src):
    lines = {}
    for a, b in comment_spans(src):
        first = src.count("\n", 0, a) + 1
        for k, text in enumerate(src[a:b].split("\n")):
            if text.strip():
                lines.setdefault(first + k, text.strip())
    return lines


def code_only(src):
    """Code with comments removed, whitespace outside strings normalised and rustfmt's trailing `,}` dropped."""
    comments, strings = scan(src)
    out, lits, last = [], [], 0
    for a, b, is_comment in sorted([(a, b, True) for a, b in comments] + [(a, b, False) for a, b in strings]):
        out.append(src[last:a] + (" " if is_comment else f"\0{len(lits)}\0"))
        lits += [] if is_comment else [src[a:b]]
        last = b
    code = " ".join("".join(out + [src[last:]]).split())
    code = re.sub(r"\s*([^\w\s])\s*", r"\1", code).replace(",}", "}")
    return re.sub(r"\0(\d+)\0", lambda m: lits[int(m.group(1))], code)


def rust_files(paths):
    out = subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "--", *(paths or ["crates"])],
                         cwd=ROOT, capture_output=True, text=True, check=True).stdout
    return [p for p in out.split() if p.endswith(".rs") and (ROOT / p).is_file()]


def read(p):
    return (ROOT / p).read_text(encoding="utf-8")


def read_baseline():
    if not BASELINE.exists():
        return {}
    pairs = (l.split(maxsplit=1) for l in BASELINE.read_text().splitlines() if l.strip())
    return {path: int(num) for num, path in pairs}


def selftest():
    src = 'let a = "// no"; // one\nlet b = r#"/* no */"#;\n/* two\n   three */ let c = \'"\';\n// SAFETY: ok\nlet d = b"//"; // four\n'
    assert sorted(comment_lines(src)) == [1, 3, 4, 6], comment_lines(src)
    assert comment_lines("// SAFETY: a\n// b\nx;\n// c\n") == {4: "// c"}
    assert code_only(src) == code_only(src.replace("// one", "").replace("// four", "")), "same-code"
    assert code_only('a/*c*/b') != code_only('ab') and code_only('"a b"') != code_only('"ab"')
    assert code_only("S { a: 1, }") == code_only("S {\n    a: 1\n}")


def same_code(rev):
    changed = 0
    for p in rust_files([]):
        old = subprocess.run(["git", "show", f"{rev}:{p}"], cwd=ROOT, capture_output=True, text=True)
        if old.returncode == 0 and code_only(old.stdout) != code_only(read(p)):
            print(f"{p}: code differs from {rev} (not only comments)")
            changed += 1
    return 1 if changed else 0


def main(args):
    selftest()
    if args[:1] == ["--list"]:
        for p in rust_files(args[1:]):
            for no, text in sorted(comment_lines(read(p)).items()):
                print(f"{p}:{no}: {text}")
        return 0
    if args[:1] == ["--same-code"]:
        return same_code(args[1] if len(args) > 1 else "HEAD")
    now, base = {p: len(comment_lines(read(p))) for p in rust_files([])}, read_baseline()
    if args[:1] == ["--update"]:
        new = {p: min(c, base.get(p, 0)) if BASELINE.exists() else c for p, c in now.items()}
        new = {p: c for p, c in new.items() if c}
        BASELINE.write_text("".join(f"{c} {p}\n" for p, c in sorted(new.items())))
        print(f"baseline: {sum(new.values())} comment lines in {len(new)} files")
        return 0
    worse = sorted(p for p, c in now.items() if c > base.get(p, 0))
    better = sorted(p for p, c in base.items() if now.get(p, 0) < c)
    for p in worse:
        print(f"{p}: {now[p]} comment lines, baseline {base.get(p, 0)}. No new comments: put decisions in "
              f"docs/adr/, known limits in docs/issues/ (scripts/check-comments.py --list {p})")
    for p in better:
        print(f"{p}: {now.get(p, 0)} comment lines, baseline {base[p]}: run scripts/check-comments.py --update")
    if not worse and not better:
        print(f"comments: {sum(now.values())} lines, at baseline")
    return 1 if worse or better else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
