#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-0.4.4}"
SUITE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/win-lite-target}"
BIN_DIR="$SUITE_DIR/bin"
DIST_DIR="$SUITE_DIR/dist"

cd "$SUITE_DIR"

echo "==> Building Win-Lite suite binaries..."
bash "$SUITE_DIR/scripts/build_all.sh"

LOCAL_SIGN=0
if [[ -n "${SIGN_CERT_PFX:-}" || ( -n "${SIGN_CERT_FILE:-}" && -n "${SIGN_KEY_FILE:-}" ) ]]; then
  LOCAL_SIGN=1
  echo "==> Signing inner suite binaries locally before bundling..."
  bash "$SUITE_DIR/scripts/sign_local.sh" \
    "$BIN_DIR/quicksearch.exe" \
    "$BIN_DIR/rust-explorer.exe" \
    "$BIN_DIR/rust-taskbar.exe" \
    "$BIN_DIR/win-lite-settings.exe"
fi

echo "==> Building self-contained WinLite-Setup.exe (v${VERSION})..."
CARGO_TARGET_DIR="$TARGET_DIR" WINLITE_PAYLOAD_DIR="$BIN_DIR" \
  cargo zigbuild --release --target x86_64-pc-windows-gnu -p win-lite-installer

mkdir -p "$DIST_DIR"
rm -f "$DIST_DIR/WinLite-Setup-v${VERSION}-x64.exe" \
      "$DIST_DIR/WinLite-v${VERSION}-win64-portable.zip" \
      "$DIST_DIR/SHA256SUMS.txt"

SETUP_SRC="$TARGET_DIR/x86_64-pc-windows-gnu/release/WinLite-Setup.exe"
SETUP_OUT="$DIST_DIR/WinLite-Setup-v${VERSION}-x64.exe"
cp -f "$SETUP_SRC" "$SETUP_OUT"

if [[ "$LOCAL_SIGN" -eq 1 ]]; then
  echo "==> Signing WinLite-Setup-v${VERSION}-x64.exe locally..."
  bash "$SUITE_DIR/scripts/sign_local.sh" "$SETUP_OUT"
fi

cp -f "$SETUP_OUT" "$BIN_DIR/WinLite-Setup.exe"

echo "==> Packaging portable ZIP..."
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/win-lite/bin" "$STAGE/win-lite/scripts" \
  "$STAGE/win-lite/quicksearch/scripts" \
  "$STAGE/win-lite/rust-explorer/scripts" \
  "$STAGE/win-lite/rust-taskbar/scripts"

for exe in quicksearch.exe rust-explorer.exe rust-taskbar.exe win-lite-settings.exe; do
  cp -f "$BIN_DIR/$exe" "$STAGE/win-lite/bin/$exe"
done
cp -f "$SUITE_DIR/scripts/install_all.ps1" "$STAGE/win-lite/scripts/"
cp -f "$SUITE_DIR/quicksearch/scripts/integrate_windows.ps1" "$STAGE/win-lite/quicksearch/scripts/"
cp -f "$SUITE_DIR/rust-explorer/scripts/set_default_explorer.ps1" "$STAGE/win-lite/rust-explorer/scripts/"
cp -f "$SUITE_DIR/rust-taskbar/scripts/integrate_taskbar.ps1" "$STAGE/win-lite/rust-taskbar/scripts/"
cp -f "$SUITE_DIR/README.md" "$STAGE/win-lite/"
if [[ -f "$SUITE_DIR/CODE_SIGNING.md" ]]; then
  cp -f "$SUITE_DIR/CODE_SIGNING.md" "$STAGE/win-lite/"
fi

PORTABLE_OUT="$DIST_DIR/WinLite-v${VERSION}-win64-portable.zip"
(cd "$STAGE" && zip -r -9 "$PORTABLE_OUT" win-lite >/dev/null)

(cd "$DIST_DIR" && sha256sum "WinLite-Setup-v${VERSION}-x64.exe" "WinLite-v${VERSION}-win64-portable.zip" > SHA256SUMS.txt)

echo ""
echo "==> Release artifacts ready in $DIST_DIR:"
ls -lh "$DIST_DIR"
echo ""
echo "Checksum verification:"
cat "$DIST_DIR/SHA256SUMS.txt"
echo ""
echo "Publish to GitHub Releases with:"
echo "  gh release create v${VERSION} \\"
echo "    \"$SETUP_OUT\" \\"
echo "    \"$PORTABLE_OUT\" \\"
echo "    \"$DIST_DIR/SHA256SUMS.txt\" \\"
echo "    --title \"Win-Lite v${VERSION}\" --generate-notes"
