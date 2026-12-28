#!/bin/bash
# cargo check of every optional feature of iron-sheets: each one left out of the full set, then each one alone on top
# of the minimal set + typst. The feature list lives only here.
# usage: scripts/check-features.sh [feature...]   (no arguments: all features)
# CARGO picks the cargo command (default `cargo`, e.g. a wrapper that limits memory); CARGO_TARGET_DIR passes through.
set -euo pipefail
cd "$(dirname "$0")/.."
ALL=typst,pdf,typst-packages,font-lilex,kanban,git,excalidraw,pdf-view,office,calendar,mermaid,d2,codehl,wayland,x11,accesskit,image-extra,system-fonts,spell,spell-download,updater,remote-images,quotes,webview,collab,plugins,terminal,i18n,graph,svg
cargo=${CARGO:-cargo}
features=("$@")
[ $# -gt 0 ] || IFS=, read -ra features <<<"$ALL"
for f in "${features[@]}"; do
  [[ ",$ALL," == *",$f,"* ]] || { echo "unknown feature: $f" >&2; exit 1; }
  rest=$(sed "s/,$f,/,/;s/^,//;s/,$//" <<<",$ALL,")
  echo "== all but $f"
  $cargo check -p iron-sheets --no-default-features --features "ui-egui,$rest"
  echo "== minimal + typst + $f"
  $cargo check -p iron-sheets --no-default-features --features "ui-egui,wayland,x11,typst,$f"
done
