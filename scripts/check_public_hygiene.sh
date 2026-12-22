#!/usr/bin/env bash
set -euo pipefail

# Generic public-repository hygiene check.
# Fails if tracked files include secrets, local binaries/backups, internal handoff docs,
# or machine-specific home/mount paths.

REPO_ROOT="$(git rev-parse --show-toplevel)"
cd "$REPO_ROOT"

SELF_PATH="scripts/check_public_hygiene.sh"
FAILED=0

fail() {
  echo "[hygiene] FAIL: $1" >&2
  FAILED=1
}

# 1. Forbidden tracked filenames
FORBIDDEN_FILES="$(git ls-files | grep -E '(^|/)(\.env(\..+)?|[^/]+\.env|HANDOFF\.md)$|\.(pfx|pem|key|p12|reg|exe|dll|pdb|res|bak)$' | grep -vE '(^|/)\.env\.example$' || true)"
if [[ -n "$FORBIDDEN_FILES" ]]; then
  fail "Forbidden tracked files detected:"
  echo "$FORBIDDEN_FILES" >&2
fi

# 2. WSL host mount paths (e.g. /mnt/c/...)
MOUNT_HITS="$(git grep -n -E '/mnt/[a-zA-Z]/' -- . ":!$SELF_PATH" || true)"
if [[ -n "$MOUNT_HITS" ]]; then
  fail "WSL host mount paths detected:"
  echo "$MOUNT_HITS" >&2
fi

# 3. Non-generic /home/<user>/ paths
HOME_HITS="$(git grep -n -E '/home/[A-Za-z0-9._-]+/' -- . ":!$SELF_PATH" | grep -vE '/home/(alice|demo|runner|user)/' || true)"
if [[ -n "$HOME_HITS" ]]; then
  fail "Non-generic /home/<user>/ paths detected:"
  echo "$HOME_HITS" >&2
fi

# 4. Non-generic Windows user profile paths (C:\Users\<name>\ or C:/Users/<name>/)
USER_HITS="$(git grep -n -i -E 'C:[\\/]+Users[\\/]+[^\\/[[:space:]"'\''`)>]+[\\/]' -- . ":!$SELF_PATH" | grep -viE 'Users[\\/]+(alice|demo|me|user|test|example|public|default|<user>|\.\.\.)[\\/]' || true)"
if [[ -n "$USER_HITS" ]]; then
  fail "Non-generic Windows user profile paths detected:"
  echo "$USER_HITS" >&2
fi

# 5. Common secret & private key patterns
SECRET_HITS="$(git grep -n -E 'AKIA[0-9A-Z]{16}|ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{20,}|sk-[A-Za-z0-9]{20,}|AIza[0-9A-Za-z_-]{35}|-----BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY-----' -- . ":!$SELF_PATH" || true)"
if [[ -n "$SECRET_HITS" ]]; then
  fail "Potential secret or private key detected:"
  echo "$SECRET_HITS" >&2
fi

if [[ "$FAILED" -ne 0 ]]; then
  exit 1
fi

echo "[hygiene] OK: no secrets, forbidden files, or machine-specific paths found."
