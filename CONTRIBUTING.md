# Contributing to Win-Lite

Thank you for contributing to Win-Lite! Bug reports, feature ideas, and pull requests are welcome.

## Workspace Layout

- `win-lite-core` — Shared Direct2D rendering, theme presets, popup menus, and Win32 helpers
- `quicksearch` — Start Menu (`Win`) and Spotlight launcher (`Alt+Space` / `Win+S`)
- `rust-explorer` — Tabbed File Explorer (`Win+E`)
- `rust-taskbar` — Taskbar, Quick Settings, Notification Center, Calendar/Focus, Media/Radio, Task View, and `Alt+Tab`
- `win-lite-settings` — Settings and theme studio synced across all apps
- `win-lite-installer` — Per-user (`HKCU`) installer and uninstaller

## Prerequisites

- **Rust** (stable toolchain)
- **Windows:** MSVC build tools (default target)
- **Linux / WSL:** `rustup target add x86_64-pc-windows-gnu`, `zig`, and `cargo-zigbuild`

## Checks Before Opening a Pull Request

Run all three checks locally:

```bash
# 1. Workspace unit tests
cargo test --workspace --lib

# 2. Cross-compile release binaries with zero warnings (WSL/Linux)
bash scripts/build_all.sh

# 3. Repository hygiene check (secrets, forbidden files, machine-specific paths)
bash scripts/check_public_hygiene.sh
```

## Design & Coding Guidelines

- **100% per-user (`HKCU`):** No admin rights required, no telemetry, and never modify Windows system files or `Winlogon\Shell`.
- **Reversible integration:** Keep install/restore changes clean and undoable via uninstall or `--restore-native`.
- **Zero compiler warnings:** Fix warnings before submitting.
- **Safety & responsiveness:** Avoid holding mutexes across Win32/COM/D2D/disk calls, and clean up OS/COM handles with RAII guards.
- **Public hygiene:** Never commit `.env` files, certificates, keys, binaries, or machine-specific paths.

## Reporting Bugs & Security Issues

- **Bugs & feature requests:** Open an issue using the templates in [GitHub Issues](https://github.com/Watchdogitsme/Win-lite/issues).
- **Security vulnerabilities:** Follow [SECURITY.md](SECURITY.md) and submit a [private security advisory](https://github.com/Watchdogitsme/Win-lite/security/advisories/new).
