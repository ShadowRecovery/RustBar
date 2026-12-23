# Code Signing Policy

Release binaries are compiled exclusively from the public source code in [`Watchdogitsme/Win-lite`](https://github.com/Watchdogitsme/Win-lite) on GitHub-hosted runners and attested with **GitHub Build Provenance Attestations** (SLSA / Sigstore) plus `SHA256SUMS.txt`.

Authenticode code signing is **not yet active** while the project builds community adoption (we intend to reapply for free open-source signing through [SignPath Foundation](https://signpath.org/) once eligibility thresholds are met). The release workflow already supports optional SignPath Foundation signing and optional local `osslsigncode` signing.

## Covered Artifacts

All binaries built and released by this project are compiled strictly from the public source code in [`Watchdogitsme/Win-lite`](https://github.com/Watchdogitsme/Win-lite) — no third-party executables are re-signed:

1. `quicksearch.exe`
2. `rust-explorer.exe`
3. `rust-taskbar.exe`
4. `win-lite-settings.exe`
5. `WinLite-Setup-v<version>-x64.exe` (bundles the 4 inner binaries above; signed after them when signing is enabled)

`WinLite-v<version>-win64-portable.zip` contains the same 4 inner executables, integration scripts, and documentation. `SHA256SUMS.txt` is generated strictly after packaging and any signing step completes.

## Build Provenance

- **CI workflow:** [`.github/workflows/release.yml`](.github/workflows/release.yml)
- **Trigger:** Release tags matching `v*` on GitHub-hosted `ubuntu-latest` runners
- **Signing order:**
  1. Hygiene check (`scripts/check_public_hygiene.sh`) and unit tests (`cargo test --workspace --lib`)
  2. Cross-compile `quicksearch.exe`, `rust-explorer.exe`, `rust-taskbar.exe`, and `win-lite-settings.exe`
  3. Upload unsigned inner binaries (and submit to SignPath when SignPath secrets are configured)
  4. Build `WinLite-Setup.exe` with `WINLITE_PAYLOAD_DIR` pointing at the inner binaries
  5. Upload unsigned installer (and submit to SignPath when SignPath secrets are configured)
  6. Package the portable ZIP from the inner binaries and generate `SHA256SUMS.txt`
  7. Generate GitHub Build Provenance Attestations (`actions/attest-build-provenance@v2`) for `WinLite-Setup-v<version>-x64.exe` and `WinLite-v<version>-win64-portable.zip`
  8. Publish the GitHub Release

## Team Roles

| Role | GitHub Account |
| --- | --- |
| Committers & Reviewers | [`@Watchdogitsme`](https://github.com/Watchdogitsme) |
| Release Signing Approvers | [`@Watchdogitsme`](https://github.com/Watchdogitsme) |

## Privacy & Security Policy

Win-Lite performs 100% per-user (`HKCU`) shell integration, requires no administrator privileges, collects no telemetry, and never modifies Windows system files or `Winlogon\Shell`. All signing credentials are stored exclusively in GitHub Actions Secrets and never committed to source control.

## Windows SmartScreen & Verification

Until Authenticode code signing is active for a given release (or while SmartScreen reputation builds for a newly issued certificate), Windows Defender SmartScreen may display an *"Unknown publisher"* warning. Always verify downloads before running them:

```powershell
# 1. Verify GitHub Build Provenance Attestation (releases published after attestation CI setup)
gh attestation verify .\WinLite-Setup-v0.4.4-x64.exe --owner Watchdogitsme

# 2. Verify SHA-256 checksum against SHA256SUMS.txt
Get-FileHash .\WinLite-Setup-v0.4.4-x64.exe -Algorithm SHA256

# 3. Verify Authenticode signature (locally signed or future signed releases)
Get-AuthenticodeSignature .\WinLite-Setup-v0.4.4-x64.exe | Format-List Status, SignerCertificate
```

## Optional Local Signing (`osslsigncode`)

Maintainers using their own code-signing certificate locally can sign builds via [`scripts/sign_local.sh`](scripts/sign_local.sh). Copy [`.env.example`](.env.example) to `.env` (git-ignored) and set either `SIGN_CERT_PFX` or `SIGN_CERT_FILE` + `SIGN_KEY_FILE` (plus optional `SIGN_CERT_PASS`):

```bash
set -a; source .env; set +a
bash scripts/package_release.sh 0.4.4
```

When those variables are set, `scripts/package_release.sh` automatically signs all 4 inner executables before bundling them into `WinLite-Setup.exe`, signs the installer, packages the portable ZIP, and writes `SHA256SUMS.txt` last.
