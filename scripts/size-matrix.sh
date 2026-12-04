#!/bin/bash
# Release size and first-frame time of one feature set (docs/plans/minimal-build.md).
# usage: scripts/size-matrix.sh default | scripts/size-matrix.sh <cargo features list, e.g. ui-egui,wayland,x11>
# CARGO picks the cargo command (default `cargo`; agents use target/agents/mcargo with CARGO_TARGET_DIR=target/agents/slot-a).
# Fat LTO, ~10 min: run one feature set at a time.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
args=(build --release -p iron-sheets -j 2)
[ "${1:-default}" = default ] || args+=(--no-default-features --features "$1")
${CARGO:-cargo} "${args[@]}"
bin=$CARGO_TARGET_DIR/release/iron-sheets
echo "features: ${1:-default}"
echo "bytes: $(stat -c %s "$bin")"
# 300 small notes, same shape as the README startup method
notes=$(mktemp -d); trap 'rm -rf "$notes"' EXIT
for i in $(seq 300); do printf '# Note %s\n\nSee [[Note %s]].\n' "$i" $((i % 300 + 1)) > "$notes/n$i.md"; done
home=$(mktemp -d); trap 'rm -rf "$notes" "$home"' EXIT
for _ in $(seq 9); do
  out=$(IRON_SHEETS_HOME=$home "$bin" "$notes" --bench-startup)
  ms=$(sed -n 's/^MILESTONE frame 1 //p' <<<"$out")
  [ -n "$ms" ] || { echo "a run printed no first-frame milestone" >&2; exit 1; }
  echo "$ms"
done | sort -n > "$home/runs"
echo "first frame, median of 9 (ms): $(sed -n 5p "$home/runs")"
