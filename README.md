# Win-Lite

Lightweight native Rust replacements for the heaviest Windows 11 shell surfaces — Start Menu, Search, File Explorer, Taskbar, and flyouts — built with Win32, Direct2D/DirectWrite, and DWM backdrops.

## Install (Recommended)

1. Download **`WinLite-Setup-vX.Y.Z-x64.exe`** from the [GitHub Releases](https://github.com/Watchdogitsme/Win-lite/releases) page and run it.
   - Installs per-user under `%LOCALAPPDATA%\WinLite` (**no admin rights required**).
2. Pick the components you want, whether to start with Windows, and optional Desktop shortcuts.
3. Uninstall anytime from **Windows Settings → Installed apps → Win-Lite** or the Start Menu **Uninstall Win-Lite** shortcut to restore stock Windows defaults.

<details>
<summary>Silent CLI install & uninstall flags</summary>

```powershell
.\WinLite-Setup-v0.4.2-x64.exe --silent [--dir <path>] [--no-taskbar] [--no-explorer] [--no-quicksearch] [--no-autostart] [--desktop-shortcut] [--no-launch]
.\WinLite-Setup-v0.4.2-x64.exe --uninstall --silent [--remove-data]
```

</details>

## What's Included

- **QuickSearch & Start Menu** — Instant Spotlight launcher (`Alt+Space`), Start Menu (`Win`), built-in calculator, unit conversions, settings palette, and folder-scoped search.
- **Rust Explorer** — Tabbed native File Explorer (`Win+E`) with dual-pane mode, native shell context menus, archive extract/compress, WSL browsing, and OLE drag-and-drop.
- **Rust Taskbar** — Minimal taskbar with smooth Quick Settings, Notification Center, collapsible Calendar & Focus bar, system tray overflow with native app context menus, and multi-monitor support.
- **Win-Lite Settings** — Central settings and theme studio (OLED Obsidian, Adaptive Liquid Glass, Mica, Linear Dark, Catppuccin, Tokyo Night, and Custom themes) synced across all apps.

## Shortcuts & Quick Usage

- **Start Menu:** Press `Win` or click the taskbar Start button
- **Search / Spotlight:** Press `Alt+Space` or `Win+S`
- **File Explorer:** Press `Win+E` or open any folder (`rust-explorer.exe`)
- **Restore stock taskbar:** Run `rust-taskbar.exe --restore-native` or exit from the tray menu
- **Settings & Themes:** Click the gear icon in Rust Explorer or launch `win-lite-settings.exe`

## Safe & Reversible

- **100% per-user (`HKCU`):** Requires no administrator privileges.
- **Non-destructive:** Never modifies Windows system files or `Winlogon\Shell`.
- **Clean uninstall:** Automatically restores the native Windows taskbar, search box, and folder associations.

## Code Signing & SmartScreen

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). See [CODE_SIGNING.md](CODE_SIGNING.md) for the full signing policy, provenance details, and verification commands.

> **Note:** Until SignPath Foundation signing is active for a release (or while SmartScreen reputation builds for a new certificate), Windows may show an *"Unknown publisher"* warning. Always verify downloads against `SHA256SUMS.txt` from the Releases page.

<details>
<summary>Building from source (Developers)</summary>

Workspace crates: `win-lite-core`, `quicksearch`, `rust-explorer`, `rust-taskbar`, `win-lite-settings`, `win-lite-installer`.

Run unit tests:
```bash
cargo test --workspace --lib
```

Cross-compile release binaries from WSL/Linux (requires `cargo-zigbuild`):
```bash
bash scripts/build_all.sh
```

Package installer, portable ZIP, and SHA-256 checksums:
```bash
bash scripts/package_release.sh 0.4.2
```

Or integrate/restore local builds directly with the reversible PowerShell script (`HKCU`-only):
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\install_all.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\install_all.ps1 -Restore
```

</details>
