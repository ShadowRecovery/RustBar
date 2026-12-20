# Rust Explorer

Lightweight Windows 11-styled File Explorer written in Rust (Win32 + double-buffered GDI + DWM Mica/Dark mode), built to replace heavy File Explorer windows (`explorer.exe` ~443 MB) without touching `Winlogon\Shell` or WSL.

## Features
- **Windows 11 Fluent Dark UI**: Mica backdrop, rounded corners, dark titlebar, tab strip, clickable breadcrumb address bar, command bar, left sidebar (`This PC`, Quick Access, Drives with capacity bars, `Linux (WSL)`), sortable Details view (`Name`, `Date modified`, `Type`, `Size`), and live `RAM` status bar.
- **Real Windows Shell Integration**: Native 16×16 & 32×32 Windows icons (`SHGetFileInfoW`), `CF_HDROP` + `Preferred DropEffect` clipboard (Cut/Copy/Paste interoperable with Windows apps), Recycle Bin delete (`SHFileOperationW`), inline rename (`F2`), Properties dialog, Windows Terminal launch, and scoped **QuickSearch** launch (`QuickSearch` button / context menu).
- **Single-Instance Tab Handoff**: Launching `rust-explorer.exe "C:\Some\Folder"` or `--select "C:\Some\File.txt"` opens a new tab inside the running window (override with `--new-window`).

## Shortcuts
- `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab`: New tab / Close tab / Switch tab
- `Ctrl+L` or `Alt+D`: Edit path bar
- `Ctrl+F`: Live filter box (`Enter` opens selected or launches `QuickSearch --dir`)
- `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace`: Back / Forward / Up
- `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A`: Copy / Cut / Paste / Select all
- `Ctrl+Shift+N` / `F2` / `Del` / `Shift+Del` / `F5`: New folder / Rename / Recycle / Permanent delete / Refresh

## Build & Integration
Build from WSL:
```bash
bash rust-explorer/scripts/build.sh
```
Optional — set as `HKCU` default folder handler + create Start Menu shortcut:
```powershell
powershell -ExecutionPolicy Bypass -File .\rust-explorer\scripts\set_default_explorer.ps1
```
Revert anytime:
```powershell
powershell -ExecutionPolicy Bypass -File .\rust-explorer\scripts\set_default_explorer.ps1 -Restore
```
