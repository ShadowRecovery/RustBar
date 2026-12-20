#!/usr/bin/env bash
set -euo pipefail

SUITE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/win-lite-target}"
BIN_DIR="$SUITE_DIR/bin"

cd "$SUITE_DIR"
CARGO_TARGET_DIR="$TARGET_DIR" cargo zigbuild --release --target x86_64-pc-windows-gnu \
  -p quicksearch -p rust-explorer -p rust-taskbar -p win-lite-settings

mkdir -p "$BIN_DIR"
for exe in quicksearch.exe rust-explorer.exe rust-taskbar.exe win-lite-settings.exe; do
  cp -f "$TARGET_DIR/x86_64-pc-windows-gnu/release/$exe" "$BIN_DIR/$exe"
done

ls -lh "$BIN_DIR/quicksearch.exe" "$BIN_DIR/rust-explorer.exe" "$BIN_DIR/rust-taskbar.exe" "$BIN_DIR/win-lite-settings.exe"
