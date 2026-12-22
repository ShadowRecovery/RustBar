# Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Covered Artifacts

All binaries built and signed by this project are compiled strictly from the public source code in [`Watchdogitsme/Win-lite`](https://github.com/Watchdogitsme/Win-lite) — no third-party executables are re-signed:

1. `quicksearch.exe`
2. `rust-explorer.exe`
3. `rust-taskbar.exe`
4. `win-lite-settings.exe`
5. `WinLite-Setup-v<version>-x64.exe` (bundles the 4 signed inner binaries above, and is then signed itself)

`WinLite-v<version>-win64-portable.zip` contains the same 4 signed inner executables, integration scripts, and documentation. `SHA256SUMS.txt` is generated strictly after signing completes.

## Build Provenance

- **CI workflow:** [`.github/workflows/release.yml`](.github/workflows/release.yml)
- **Trigger:** Release tags matching `v*` on GitHub-hosted `ubuntu-latest` runners
- **Signing order:**
  1. Hygiene check (`scripts/check_public_hygiene.sh`) and unit tests (`cargo test --workspace --lib`)
  2. Cross-compile `quicksearch.exe`, `rust-explorer.exe`, `rust-taskbar.exe`, and `win-lite-settings.exe`
  3. Upload unsigned inner binaries and submit to SignPath for signing
  4. Build `WinLite-Setup.exe` with `WINLITE_PAYLOAD_DIR` pointing at the signed inner binaries
  5. Upload unsigned installer and submit to SignPath for signing
  6. Package the portable ZIP from the signed inner binaries, regenerate `SHA256SUMS.txt`, and publish the GitHub Release

## Team Roles

| Role | GitHub Account |
| --- | --- |
| Committers & Reviewers | [`@Watchdogitsme`](https://github.com/Watchdogitsme) |
| Release Signing Approvers | [`@Watchdogitsme`](https://github.com/Watchdogitsme) |

## Privacy & Security Policy

Win-Lite performs 100% per-user (`HKCU`) shell integration, requires no administrator privileges, collects no telemetry, and never modifies Windows system files or `Winlogon\Shell`. All signing credentials are stored exclusively in GitHub Actions Secrets and never committed to source control.

## Windows SmartScreen & Verification

Until SignPath Foundation signing is active for a given release (or while SmartScreen reputation builds for a newly issued certificate), Windows Defender SmartScreen may display an *"Unknown publisher"* warning. You can inspect the download before running it:

```powershell
# Verify Authenticode signature (signed releases)
Get-AuthenticodeSignature .\WinLite-Setup-v0.4.2-x64.exe | Format-List Status, SignerCertificate

# Verify SHA-256 checksum against SHA256SUMS.txt
Get-FileHash .\WinLite-Setup-v0.4.2-x64.exe -Algorithm SHA256
```

## Optional Local Signing (`osslsigncode`)

Maintainers using their own code-signing certificate locally can sign builds via [`scripts/sign_local.sh`](scripts/sign_local.sh). Copy [`.env.example`](.env.example) to `.env` (git-ignored) and set either `SIGN_CERT_PFX` or `SIGN_CERT_FILE` + `SIGN_KEY_FILE` (plus optional `SIGN_CERT_PASS`):

```bash
set -a; source .env; set +a
bash scripts/package_release.sh 0.4.2
```

When those variables are set, `scripts/package_release.sh` automatically signs all 4 inner executables before bundling them into `WinLite-Setup.exe`, signs the installer, packages the portable ZIP, and writes `SHA256SUMS.txt` last.
