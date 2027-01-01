#!/usr/bin/env python3
"""Find where a behaviour lives: find-code.py [-n N] <plain words>, or --check.

Ranks source files by three signals: words in the file, words in one function,
and words in the subjects of commits that changed the file. --check asks for the last
20 small fixes, with the history before each, and expects a changed file in the top five.
"""
import argparse
import collections
import math
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = re.compile(r"(crates|plugins)/.+\.rs$")
TEST = re.compile(r"test")
FN = re.compile(r"^[ \t]*(?:pub(?:\([^)]*\))? )?(?:async |const |unsafe )*fn (\w+)", re.M)
STOP = set(
    "a an the of to in is are be it its for on and or not no with when while that this by as at from "
    "does do has have into only one before after where how what which".split()
)


def git(*args):
    out = subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, check=True)
    return out.stdout.decode("utf-8", "replace")


def words(text):
    text = re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", text).lower()
    return re.findall(r"[a-z0-9]+", text)


def bm25(query, docs):
    size = [sum(d.values()) for d in docs]
    mean = sum(size) / max(1, len(size)) or 1
    score = collections.Counter()
    for w in query:
        hits = [i for i, d in enumerate(docs) if w in d]
        idf = math.log(1 + (len(docs) - len(hits) + 0.5) / (len(hits) + 0.5))
        for i in hits:
            tf = docs[i][w]
            score[i] += idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * size[i] / mean))
    return score


def history(query, rev, files):
    commits, cur = [], None
    for line in git("log", "--no-merges", "--format=@%s", "--name-only", rev).splitlines():
        if line.startswith("@"):
            cur = (line[1:], [])
            commits.append(cur)
        elif line in files:
            cur[1].append(line)
    commits = [c for c in commits if 0 < len(c[1]) <= 15]
    score, why = collections.Counter(), {}
    for i, s in bm25(query, [collections.Counter(words(c[0])) for c in commits]).most_common(60):
        for f in commits[i][1]:
            score[f] += s / len(commits[i][1]) ** 0.5
            why.setdefault(f, commits[i][0])
    return score, why


def rank(query, rev="HEAD"):
    query = [w for w in dict.fromkeys(words(query)) if w not in STOP and len(w) > 2]
    files = [f for f in git("ls-files").splitlines() if SOURCE.match(f) and not TEST.search(f)]
    text = {f: (ROOT / f).read_text("utf-8", "replace") for f in files if (ROOT / f).is_file()}
    files = list(text)
    fns = []
    for f in files:
        starts = list(FN.finditer(text[f]))
        ends = [m.start() for m in starts[1:]] + [len(text[f])]
        fns += [(f, m[1], m.start(1), text[f][m.start() : e]) for m, e in zip(starts, ends)]
    by_file = bm25(query, [collections.Counter(words(text[f])) for f in files])
    by_fn = bm25(query, [collections.Counter(words(x[0] + " " + x[3])) for x in fns])
    past, why = history(query, rev, set(files))
    best = collections.defaultdict(list)
    for i, _ in by_fn.most_common(300):
        f, name, at, _ = fns[i]
        best[f].append(f"{name}:{text[f].count(chr(10), 0, at) + 1}")
    total = collections.Counter()
    for ranked in ([files[i] for i, _ in by_file.most_common(20)], list(best)[:20], [f for f, _ in past.most_common(20)]):
        for place, f in enumerate(ranked):
            total[f] += 1 / (20 + place)
    return [(f, best[f][:4], why.get(f, "")) for f, _ in total.most_common(20)]


def check():
    asked = found = 0
    for line in git("log", "--no-merges", "-n", "400", "--format=%h %s").splitlines():
        rev, subject = line.split(" ", 1)
        fix = re.match(r"fix(\([^)]*\))?: (.+)", subject)
        if not fix or asked == 20:
            continue
        changed = [f for f in git("show", "--name-only", "--format=", rev).split() if SOURCE.match(f) and not TEST.search(f)]
        if 0 < len(changed) <= 5 and all((ROOT / f).is_file() for f in changed):
            asked += 1
            found += any(f in changed for f, _, _ in rank(fix[2], rev + "^")[:5])
    print(f"{found} of {asked} fixes found in the top five")
    return found * 10 >= asked * 6


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("query", nargs="*")
    p.add_argument("-n", type=int, default=8)
    p.add_argument("--check", action="store_true")
    a = p.parse_args()
    if a.check:
        raise SystemExit(not check())
    if not a.query:
        p.error("say what to look for")
    for f, names, commit in rank(" ".join(a.query))[: a.n]:
        print(f, " ".join(names), f"| {commit[:90]}" if commit else "")
