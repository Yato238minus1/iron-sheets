#!/bin/bash
# Packs a release build into dist/ for the GitHub release (.github/workflows/release.yml, docs/release.md).
# usage: scripts/package-release.sh <target> [default|full]   after `cargo build -p iron-sheets --release [--all-features]`
#   x86_64-unknown-linux-gnu: iron-sheets[-full]-<version>-<target>.tar.gz (binary, desktop file, icons, install script)
#   x86_64-pc-windows-msvc:   iron-sheets[-full]-<version>-<target>.zip (the .exe)
# Both also get the bare executable as iron-sheets[-full]-<target>[.exe]: the asset the in-app updater downloads.
set -euo pipefail
cd "$(dirname "$0")/.."
target=$1
variant=${2:-default}
case $variant in
  default) stem=iron-sheets ;;
  full) stem=iron-sheets-full ;;
  *) echo "unknown variant: $variant (expected default or full)" >&2; exit 1 ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name=$stem-$version-$target
rm -rf dist
mkdir -p "dist/$name"
cp LICENSE THIRD-PARTY-LICENSES.txt "dist/$name/"
case $target in
  *windows*)
    cp target/release/iron-sheets.exe "dist/$name/"
    cp target/release/iron-sheets.exe "dist/$stem-$target.exe"
    (cd dist && 7z a -tzip "$name.zip" "$name" >/dev/null)
    ;;
  *)
    mkdir -p "dist/$name/assets" "dist/$name/scripts"
    cp target/release/iron-sheets "dist/$name/"
    cp assets/iron-sheets.desktop assets/icon.png assets/icon.svg "dist/$name/assets/"
    cp scripts/install-linux.sh "dist/$name/scripts/"
    cp target/release/iron-sheets "dist/$stem-$target"
    tar -C dist -czf "dist/$name.tar.gz" "$name"
    ;;
esac
rm -rf "dist/$name"
ls -l dist
