# Win-Lite

Unified folder containing our lightweight native Rust replacements for Windows Search, Start Menu, File Explorer, and the Windows 11 Taskbar & remaining shell flyouts (built with Win32 + Direct2D + DirectWrite + DWM Acrylic/Mica).

## Folder Layout
- `bin/` — Compiled release executables (`quicksearch.exe`, `rust-explorer.exe`, `rust-taskbar.exe`, `win-lite-settings.exe`)
- `dist/` — GitHub Release outputs (`WinLite-Setup-v*-x64.exe`, portable `.zip`, `SHA256SUMS.txt`)
- `quicksearch/` — Source & build scripts for QuickSearch + Start Menu + SearchHost Guardian
- `rust-explorer/` — Source & build scripts for Rust File Explorer (with OLE drag-and-drop)
- `rust-taskbar/` — Source & build scripts for Rust Taskbar + Task View + Quick Settings + Calendar/Focus + Tray Overflow + Widgets Guardian
- `win-lite-settings/` — Standalone Settings & Theme Creator UI
- `win-lite-installer/` — Native self-contained GUI installer & uninstaller (`WinLite-Setup.exe`)
- `scripts/` — Suite build (`build_all.sh`), release packager (`package_release.sh`), and Windows HKCU integration (`install_all.ps1`)
- `backup/` — Automatic HKCU registry backups for clean `-Restore`

## Quick Usage
- **Start Menu**: Click the taskbar Start button or press the `Win` key
- **Search**: `Alt+Space` or `Win+S`
- **File Explorer**: `Win+E` or open any folder (`rust-explorer.exe`)
- **Taskbar & Flyouts**: Launch `rust-taskbar.exe` (use `--restore-native` or tray menu to restore the stock taskbar anytime)
- **Settings & Theme Creator**: Click the gear icon in Rust Explorer or launch `win-lite-settings.exe`

## Install from GitHub Releases (Recommended)
1. Download **`WinLite-Setup-vX.Y.Z-x64.exe`** from the GitHub Releases page and run it (per-user `HKCU` install under `%LOCALAPPDATA%\WinLite`, **no admin rights required**).
2. Choose which components to enable, whether to start with Windows, and whether to create Desktop shortcuts.
3. Uninstall cleanly anytime from **Windows Settings → Installed apps → Win-Lite** or the Start Menu **Uninstall Win-Lite** shortcut (automatically restores the native Windows taskbar, search box, and folder associations).

Silent CLI flags are also supported:
```powershell
.\WinLite-Setup-v0.4.1-x64.exe --silent [--dir <path>] [--no-taskbar] [--no-explorer] [--no-quicksearch] [--no-autostart] [--desktop-shortcut] [--no-launch]
.\WinLite-Setup-v0.4.1-x64.exe --uninstall --silent [--remove-data]
```

## Build, Package & Script Setup
Build all suite executables from WSL:
```bash
bash scripts/build_all.sh
```

Build GitHub Release installer + portable ZIP + checksums (outputs to `dist/`):
```bash
bash scripts/package_release.sh 0.4.1
```

Or use the reversible PowerShell script setup directly (`HKCU`-only):
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\install_all.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\install_all.ps1 -Restore
```
