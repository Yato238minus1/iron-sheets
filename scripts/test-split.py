#!/usr/bin/env python3
"""Run a crate's tests split over several processes, or one test many times at once.

  test-split.py -p iron-sheets --test it            every test, split over 4 processes
  test-split.py -n 6 -p iron-sheets-core --lib      over 6 processes
  test-split.py --load 16 --only tree_select::drag -p iron-sheets --test it
                                                    16 copies at once: does it hold under load?

Other arguments go to `cargo test`. Fails when a test fails or when a listed test did not run.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time

MAX_ARGS = 30000


def build(cargo_args):
    cmd = [os.environ.get("CARGO", "cargo"), "test", "--no-run", "--message-format=json-render-diagnostics", *cargo_args]
    out = subprocess.run(cmd, stdout=subprocess.PIPE, text=True, encoding="utf-8")
    if out.returncode:
        sys.exit(out.returncode)
    found = [json.loads(line) for line in out.stdout.splitlines() if line.startswith("{")]
    return [
        (m["executable"], os.path.dirname(m["manifest_path"]))
        for m in found
        if m.get("executable") and m.get("profile", {}).get("test")
    ]


def tests(exe, cwd, only):
    out = subprocess.run([exe, "--list"], cwd=cwd, stdout=subprocess.PIPE, text=True, encoding="utf-8", check=True)
    names = [line[:-6] for line in out.stdout.splitlines() if line.endswith(": test")]
    return [n for n in names if only in n]


def chunks(names):
    part, size = [], 0
    for n in names:
        if size + len(n) + 3 > MAX_ARGS:
            yield part
            part, size = [], 0
        part.append(n)
        size += len(n) + 3
    if part:
        yield part


def run(exe, cwd, groups, threads):
    jobs = []
    for names in groups:
        log = tempfile.TemporaryFile("w+", encoding="utf-8", errors="replace")
        cmd = [exe, "--exact", "--test-threads", str(threads), *names]
        jobs.append((names, log, subprocess.Popen(cmd, cwd=cwd, stdout=log, stderr=subprocess.STDOUT)))
    for names, log, p in jobs:
        p.wait()
        log.seek(0)
        yield names, log.read(), p.returncode
        log.close()


def main():
    cpus = os.cpu_count() or 4
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("-n", type=int, default=4, help="processes (default 4)")
    p.add_argument("--only", default="", help="tests whose name contains this")
    p.add_argument("--load", type=int, metavar="COPIES", help="run every chosen test this many times at once")
    a, cargo_args = p.parse_known_args()
    bad = False
    for exe, cwd in build(cargo_args):
        names, start = tests(exe, cwd, a.only), time.time()
        if a.load:
            for name in names:
                logs = [log for _, log, code in run(exe, cwd, [[name]] * a.load, 1) if code]
                print(f"{name}: {len(logs)} of {a.load} failed")
                if logs:
                    bad = True
                    print("\n".join(logs[0].splitlines()[-25:]))
            continue
        groups = [c for i in range(a.n) for c in chunks(names[i :: a.n])]
        passed = ignored = 0
        failed, died = [], []
        for part, log, code in run(exe, cwd, groups, max(2, cpus // a.n + 1)):
            m = re.search(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", log)
            here = re.findall(r"^    (\S+)$", log.rpartition("\nfailures:\n")[2], re.M) if code else []
            passed += int(m[1]) if m else 0
            ignored += int(m[3]) if m else 0
            failed += here
            if code:
                print(log)
            if not m or sum(map(int, m.groups())) != len(part):
                died.append(f"a process ended early (exit {code}) with {len(part)} tests, first {part[0]}")
        print(f"{os.path.basename(exe)}: {passed} passed, {len(failed)} failed, {ignored} ignored of {len(names)}, {time.time() - start:.0f} s")
        for line in failed + died:
            print("  FAILED", line)
        bad |= bool(failed or died)
    sys.exit(bad)


if __name__ == "__main__":
    main()
