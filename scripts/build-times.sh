#!/usr/bin/env bash
# Compile times of the dev build: cold, no-op, and one edit per workspace crate (build and `cargo check`).
# Usage: scripts/build-times.sh [--no-cold] [dir]   (dir: target directory to use; default target/build-times)
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."
cold=1
[ "${1:-}" = "--no-cold" ] && { cold=0; shift; }
export CARGO_TARGET_DIR="${1:-target/build-times}"
if [ "$cold" = 1 ] && [ -e "$CARGO_TARGET_DIR" ]; then
    echo "$CARGO_TARGET_DIR exists: remove it for a cold build or pass --no-cold" >&2
    exit 1
fi

edited=""
restore() { [ -z "$edited" ] || { cp -p "$saved" "$edited"; touch "$edited"; edited=""; }; }
saved=$(mktemp)
trap 'restore; rm -f "$saved"' EXIT

run() {
    local name=$1 t0 t1
    shift
    t0=$(date +%s%N)
    "$@" >/dev/null 2>"$saved.log" || { cat "$saved.log" >&2; exit 1; }
    t1=$(date +%s%N)
    printf '%-28s %7.1f s\n' "$name" "$(awk "BEGIN{print ($t1-$t0)/1e9}")"
}

[ "$cold" = 0 ] || run "cold build" cargo build -p iron-sheets --timings
run "build (warm up)" cargo build -p iron-sheets
run "no-op build" cargo build -p iron-sheets
run "check (warm up)" cargo check -p iron-sheets
for c in core md typst-engine app-core ui-egui; do
    f="crates/$c/src/lib.rs"
    for what in build check; do
        cargo "$what" -p iron-sheets >/dev/null 2>&1
        cp -p "$f" "$saved"
        edited=$f
        printf '\n#[doc(hidden)]\npub fn __build_times_probe() -> u64 {\n    %s\n}\n' "$(date +%s%N)" >>"$f"
        run "$what after edit in $c" cargo "$what" -p iron-sheets
        restore
    done
done
rm -f "$saved.log"
