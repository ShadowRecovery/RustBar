#!/usr/bin/env bash
set -euo pipefail

# Optional local Authenticode signing helper using osslsigncode.
# Reads configuration strictly from environment variables (never hardcoded secrets):
#   - SIGN_CERT_PFX (+ optional SIGN_CERT_PASS), OR
#   - SIGN_CERT_FILE + SIGN_KEY_FILE (+ optional SIGN_CERT_PASS)
#   - SIGN_TIMESTAMP_URL (default: http://timestamp.digicert.com)
#   - SIGN_APP_NAME (default: Win-Lite)
#   - SIGN_APP_URL (default: https://github.com/Watchdogitsme/Win-lite)

if [[ "$#" -lt 1 ]]; then
  echo "Usage: bash scripts/sign_local.sh <file1.exe> [file2.exe ...]" >&2
  exit 2
fi

if ! command -v osslsigncode >/dev/null 2>&1; then
  echo "Error: osslsigncode is not installed. Install it (e.g. 'sudo apt install osslsigncode') and retry." >&2
  exit 1
fi

TIMESTAMP_URL="${SIGN_TIMESTAMP_URL:-http://timestamp.digicert.com}"
APP_NAME="${SIGN_APP_NAME:-Win-Lite}"
APP_URL="${SIGN_APP_URL:-https://github.com/Watchdogitsme/Win-lite}"

SIGN_ARGS=()
if [[ -n "${SIGN_CERT_PFX:-}" ]]; then
  if [[ ! -f "$SIGN_CERT_PFX" ]]; then
    echo "Error: SIGN_CERT_PFX file not found: $SIGN_CERT_PFX" >&2
    exit 1
  fi
  SIGN_ARGS+=(-pkcs12 "$SIGN_CERT_PFX")
elif [[ -n "${SIGN_CERT_FILE:-}" && -n "${SIGN_KEY_FILE:-}" ]]; then
  if [[ ! -f "$SIGN_CERT_FILE" || ! -f "$SIGN_KEY_FILE" ]]; then
    echo "Error: SIGN_CERT_FILE or SIGN_KEY_FILE not found." >&2
    exit 1
  fi
  SIGN_ARGS+=(-certs "$SIGN_CERT_FILE" -key "$SIGN_KEY_FILE")
else
  echo "Error: Set SIGN_CERT_PFX or both SIGN_CERT_FILE and SIGN_KEY_FILE." >&2
  exit 1
fi

if [[ -n "${SIGN_CERT_PASS:-}" ]]; then
  SIGN_ARGS+=(-pass "$SIGN_CERT_PASS")
fi

for target in "$@"; do
  if [[ ! -f "$target" ]]; then
    echo "Error: target file not found: $target" >&2
    exit 1
  fi
  tmp_out="${target}.signed.tmp"
  rm -f "$tmp_out"

  echo "==> Signing $(basename "$target")..."
  osslsigncode sign \
    "${SIGN_ARGS[@]}" \
    -n "$APP_NAME" \
    -i "$APP_URL" \
    -h sha256 \
    -ts "$TIMESTAMP_URL" \
    -in "$target" \
    -out "$tmp_out"

  mv -f "$tmp_out" "$target"
  osslsigncode verify -in "$target"
done
