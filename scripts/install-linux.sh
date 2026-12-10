#!/usr/bin/env sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
PREFIX=${PREFIX:-"$HOME/.local"}
DESTDIR=${DESTDIR:-}
BIN=${BIN:-"$ROOT/target/release/iron-sheets"}
[ -x "$BIN" ] || [ ! -x "$ROOT/iron-sheets" ] || BIN="$ROOT/iron-sheets"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f \
        "$DESTDIR$PREFIX/bin/iron-sheets" \
        "$DESTDIR$PREFIX/share/applications/iron-sheets.desktop" \
        "$DESTDIR$PREFIX/share/icons/hicolor/256x256/apps/iron-sheets.png" \
        "$DESTDIR$PREFIX/share/icons/hicolor/scalable/apps/iron-sheets.svg"
    echo "Removed iron-sheets from $DESTDIR$PREFIX"
    exit 0
fi

if [ ! -x "$BIN" ]; then
    echo "Binary not found at $BIN — build it first with: cargo build -p iron-sheets --release" >&2
    exit 1
fi

install -Dm755 "$BIN" "$DESTDIR$PREFIX/bin/iron-sheets"
install -Dm644 "$ROOT/assets/iron-sheets.desktop" "$DESTDIR$PREFIX/share/applications/iron-sheets.desktop"
install -Dm644 "$ROOT/assets/icon.png" "$DESTDIR$PREFIX/share/icons/hicolor/256x256/apps/iron-sheets.png"
install -Dm644 "$ROOT/assets/icon.svg" "$DESTDIR$PREFIX/share/icons/hicolor/scalable/apps/iron-sheets.svg"

echo "Installed iron-sheets to $DESTDIR$PREFIX"
