#!/usr/bin/env bash
set -euo pipefail

ARCH="${1:-x64}"
SUITE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/win-lite-target}"
BIN_DIR="$SUITE_DIR/bin"
SUITE_BINS=(quicksearch.exe rust-explorer.exe rust-taskbar.exe win-lite-settings.exe)

SHIM_DIR="$TARGET_DIR/.tool-shims"
mkdir -p "$SHIM_DIR"
for tool in x86_64-w64-mingw32-dlltool i686-w64-mingw32-dlltool; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf '#!/bin/sh\nexec zig dlltool "$@"\n' > "$SHIM_DIR/$tool"
    chmod +x "$SHIM_DIR/$tool"
  fi
done
export PATH="$SHIM_DIR:$PATH"

cd "$SUITE_DIR"

build_arch() {
  local arch="$1"
  local target=""
  local out_dir=""
  case "$arch" in
    x64)
      target="x86_64-pc-windows-gnu"
      out_dir="$BIN_DIR"
      ;;
    x86)
      target="i686-pc-windows-gnullvm"
      out_dir="$BIN_DIR/x86"
      ;;
    arm64)
      target="aarch64-pc-windows-gnullvm"
      out_dir="$BIN_DIR/arm64"
      ;;
    *)
      echo "Usage: $0 [x64|x86|arm64|all]" >&2
      exit 1
      ;;
  esac

  echo "==> Building Win-Lite ($arch -> $target)..."
  CARGO_TARGET_DIR="$TARGET_DIR" cargo zigbuild --release --target "$target" \
    -p quicksearch -p rust-explorer -p rust-taskbar -p win-lite-settings

  mkdir -p "$out_dir"
  for exe in "${SUITE_BINS[@]}"; do
    cp -f "$TARGET_DIR/$target/release/$exe" "$out_dir/$exe"
  done

  ls -lh "$out_dir/quicksearch.exe" "$out_dir/rust-explorer.exe" "$out_dir/rust-taskbar.exe" "$out_dir/win-lite-settings.exe"
}

if [[ "$ARCH" == "all" ]]; then
  build_arch x64
  build_arch x86
  build_arch arm64
else
  build_arch "$ARCH"
fi
