#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SUITE_DIR="$(cd "$ROOT_DIR/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/win-lite-target}"
BIN_DIR="$SUITE_DIR/bin"

cd "$SUITE_DIR"
CARGO_TARGET_DIR="$TARGET_DIR" cargo zigbuild --release --target x86_64-pc-windows-gnu -p win-lite-settings

mkdir -p "$BIN_DIR"
cp -f "$TARGET_DIR/x86_64-pc-windows-gnu/release/win-lite-settings.exe" "$BIN_DIR/win-lite-settings.exe"

ls -lh "$BIN_DIR/win-lite-settings.exe"
