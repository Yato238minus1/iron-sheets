#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.txt: the licenses and notices of everything a build of iron sheets ships.

usage: scripts/third-party-licenses.py           regenerate the file
       scripts/third-party-licenses.py --check   fail if the file is out of date or a license is not GPL-3.0 compatible

Covers every crate reachable from the `iron-sheets` binary without dev-dependencies, with all features, on the two
release targets, so any build we can ship is covered. License texts come from the crates' own files (LICENSE*, COPYING*,
COPYRIGHT*, NOTICE*, and every file in a `licenses/` folder: upstream notices of ported code); a license the crate ships no file for uses scripts/licenses/std/<SPDX>.txt with the crate authors
as copyright line. Hand-curated parts: scripts/licenses/bundled.txt (fonts not shipped as crate files) and
scripts/licenses/syntaxes.txt
(first line `=== Syntax definitions embedded via two-face <version>`, then the output of
`cargo run -q -p iron-sheets-ui-egui --features codehl,wayland --example syntax_licenses`).
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-LICENSES.txt"
LIC = ROOT / "scripts" / "licenses"
TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
VENDORED = [("Typst math font (crates/typst-engine/assets/fonts)", "crates/typst-engine/assets/fonts/NOTICE")]
SYNTAX_CRATE = "two-face"

# Preferred first when a crate offers a choice. Everything listed can ship inside a GPL-3.0-only program
# (fonts and data under OFL/UFL ship as separate works next to it).
ALLOWED = ["MIT", "MIT-0", "0BSD", "Zlib", "ISC", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "Unlicense", "CC0-1.0",
           "Unicode-3.0", "Unicode-DFS-2016", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "bzip2-1.0.6", "NCSA",
           "CDLA-Permissive-2.0", "MPL-2.0", "LGPL-2.1-or-later", "LGPL-3.0-or-later", "LGPL-3.0-only",
           "GPL-3.0-or-later", "GPL-3.0-only", "OFL-1.1", "Ubuntu-font-1.0"]
SOURCE_OFFER = {"MPL-2.0", "LGPL-2.1-or-later", "LGPL-3.0-or-later", "LGPL-3.0-only"}
FINGERPRINTS = [
    ("apache license", {"Apache-2.0"}), ("permission is hereby granted, free of charge", {"MIT", "MIT-0"}),
    ("neither the name", {"BSD-3-Clause"}), ("redistribution and use in source and binary forms", {"BSD-2-Clause"}),
    ("provided 'as-is', without any express or implied", {"Zlib"}), ("permission to use, copy, modify, and", {"ISC"}),
    ("mozilla public license", {"MPL-2.0"}), ("unicode", {"Unicode-3.0", "Unicode-DFS-2016"}),
    ("boost software license", {"BSL-1.0"}), ("this is free and unencumbered", {"Unlicense"}), ("cc0", {"CC0-1.0"}),
    ("sil open font license", {"OFL-1.1"}), ("community data license agreement", {"CDLA-Permissive-2.0"}),
    ("gnu general public license", {"GPL-3.0-only", "GPL-3.0-or-later"}),
    ("gnu lesser general public license", {"LGPL-2.1-or-later", "LGPL-3.0-only", "LGPL-3.0-or-later"}),
]
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)", re.I)


def run(*args):
    return subprocess.run(args, cwd=ROOT, capture_output=True, text=True, check=True).stdout


def parse(expr):
    """SPDX expression -> list of alternatives, each a sorted tuple of license ids that apply together."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expr.replace("/", " OR "))
    pos = 0

    def alternatives():
        nonlocal pos
        alts = conjunction()
        while pos < len(tokens) and tokens[pos] == "OR":
            pos += 1
            alts += conjunction()
        return alts

    def conjunction():
        nonlocal pos
        alts = factor()
        while pos < len(tokens) and tokens[pos] == "AND":
            pos += 1
            rhs = factor()
            alts = [a + b for a in alts for b in rhs]
        return alts

    def factor():
        nonlocal pos
        if tokens[pos] == "(":
            pos += 1
            alts = alternatives()
            pos += 1
            return alts
        ident, pos = tokens[pos], pos + 1
        if pos < len(tokens) and tokens[pos] == "WITH":
            ident, pos = f"{ident} WITH {tokens[pos + 1]}", pos + 2
        return [(ident,)]

    return [tuple(sorted(set(a))) for a in alternatives()]


def choose(expr):
    rank = lambda i: ALLOWED.index(i) if i in ALLOWED else len(ALLOWED)
    return min(parse(expr), key=lambda alt: (max(map(rank, alt)), len(alt)))


def classify(text):
    low = " ".join(text.lower().split())
    return {i for needle, ids in FINGERPRINTS if needle in low for i in ids}


def base(i):
    return i.split(" WITH ")[0]


def packages():
    """Non-workspace packages reachable from the iron-sheets binary over normal and build edges, on every target."""
    found = {}
    for target in TARGETS:
        meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--all-features",
                              "--filter-platform", target))
        pkgs = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        root = next(p["id"] for p in meta["packages"] if p["name"] == "iron-sheets" and p["source"] is None)
        todo, seen = [root], {root}
        while todo:
            for dep in nodes[todo.pop()]["deps"]:
                if any(k["kind"] != "dev" for k in dep["dep_kinds"]) and dep["pkg"] not in seen:
                    seen.add(dep["pkg"])
                    todo.append(dep["pkg"])
        found.update({i: pkgs[i] for i in seen if pkgs[i]["source"] is not None})
    return sorted(found.values(), key=lambda p: (p["name"], p["version"]))


def norm(text):
    return "\n".join(l.rstrip() for l in text.replace("\r\n", "\n").strip("\n").split("\n")) + "\n"


def generate():
    texts, rows, problems, offers = {}, [], [], set()

    def add(key, text, user):
        entry = texts.setdefault(key, [text, []])
        entry[1].append(user)
        return key

    for p in packages():
        name = f"{p['name']} {p['version']}"
        if not p["license"]:
            problems.append(f"{name}: no SPDX license field, review its license file and add it to ALLOWED by hand")
            continue
        alt = choose(p["license"])
        problems += [f"{name}: {i} ({p['license']}) is not in the GPL-3.0 compatible list" for i in alt
                     if i not in ALLOWED]
        offers.update(p["name"] for i in alt if i in SOURCE_OFFER)
        pkg_dir = Path(p["manifest_path"]).parent
        files = [f for f in sorted(pkg_dir.iterdir()) if f.is_file() and LICENSE_FILE.match(f.name)]
        if p.get("license_file"):
            files.append(pkg_dir / p["license_file"])
        keys, covered = [], set()
        for f in dict.fromkeys(files):
            text = norm(f.read_text(encoding="utf-8", errors="replace"))
            ids = classify(text)
            hits = {i for i in alt if base(i) in ids}
            if f.name.lower().startswith(("notice", "copyright")) or not ids or hits:
                covered |= hits
                keys.append(add(hashlib.sha1(text.encode()).hexdigest()[:10], text, name))
        upstream = [d for d in pkg_dir.iterdir() if d.is_dir() and d.name.lower() == "licenses"]
        for f in sorted(f for d in upstream for f in d.iterdir()):
            if f.is_file():
                text = norm(f.read_text(encoding="utf-8", errors="replace"))
                keys.append(add(hashlib.sha1(text.encode()).hexdigest()[:10], text, f"{name} ({f.name})"))
        for i in sorted(set(alt) - covered):
            std = LIC / "std" / f"{i}.txt"
            if not std.exists():
                problems.append(f"{name}: ships no {i} text and {std.relative_to(ROOT)} is missing")
                continue
            authors = ", ".join(p["authors"]) or f"the {p['name']} authors"
            keys.append(add(f"std:{i}", norm(std.read_text()), f"{name} (Copyright {authors})"))
        rows.append(f"{name}  {' AND '.join(alt)}  [{', '.join(dict.fromkeys(keys))}]")
    for label, path in VENDORED:
        text = norm((ROOT / path).read_text(encoding="utf-8"))
        add(hashlib.sha1(text.encode()).hexdigest()[:10], text, label)

    two_face = next(r.split()[1] for r in rows if r.split()[0] == SYNTAX_CRATE)
    if f"two-face {two_face}" not in (LIC / "syntaxes.txt").read_text():
        problems.append(f"scripts/licenses/syntaxes.txt is not for two-face {two_face}: regenerate it below its first "
                        f"line (which names the version) with `cargo run -q -p iron-sheets-ui-egui --features codehl,wayland --example syntax_licenses`")
    offer = ""
    if offers:
        names = ", ".join(sorted(offers))
        links = ", ".join(f"https://crates.io/crates/{n}" for n in sorted(offers))
        offer = (f"{names} (weak copyleft: MPL-2.0 or LGPL) are used unmodified; their sources are available at "
                 f"{links}.\n")
    out = [
        "Third-party software in iron sheets\n===================================\n\n"
        "Generated by scripts/third-party-licenses.py from the dependency tree (all features, Linux and Windows) and\n"
        "the bundled fonts and syntax definitions. iron sheets itself is licensed GPL-3.0-only (see LICENSE).\n"
        "Where a crate offers a choice of licenses, iron sheets uses it under the license shown.\n" + offer,
        (LIC / "summary.txt").read_text(),
        "Rust crates\n-----------\n\n" + "\n".join(rows) + "\n\nLicense texts\n-------------\n",
    ]
    for key, (text, users) in texts.items():
        out.append(f"=== [{key}] used by: {', '.join(users)}\n\n{text}")
    out += [(LIC / "bundled.txt").read_text(), (LIC / "syntaxes.txt").read_text()]
    return "\n".join(out), problems


def main(args):
    assert choose("MIT OR Apache-2.0") == ("MIT",)
    assert choose("(MIT OR Apache-2.0) AND Unicode-3.0") == ("MIT", "Unicode-3.0")
    assert choose("Apache-2.0 WITH LLVM-exception OR GPL-2.0-only") == ("Apache-2.0 WITH LLVM-exception",)
    text, problems = generate()
    for p in problems:
        print(p)
    if args[:1] == ["--check"]:
        stale = not OUT.exists() or OUT.read_text() != text
        if stale:
            print(f"{OUT.name} is out of date: run scripts/third-party-licenses.py")
        return 1 if stale or problems else 0
    OUT.write_text(text)
    print(f"wrote {OUT.name}: {text.count(chr(10))} lines")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
