# Changelog

All notable changes to this project are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org).

## [0.3.0] - 2026-12-25

### Added

- RustBar Start: a Start menu and search, opened with the Windows key or the bar's buttons, from Win-Lite's QuickSearch

### Changed

- Start does not pause Windows' own Start and search processes, or change Windows settings, unless you turn that on

## [0.2.0] - 2026-12-25

### Added

- `Win`+number shortcuts for the first ten apps
- `Ctrl`+`Shift`+click to run an app as administrator
- **End task** in the app menu
- Recent files in the app menu
- Drop files onto an app to open them in it
- A RustBar icon of its own

## [0.1.1] - 2026-12-25

### Fixed

- Window previews stay open when the pointer moves up into them
- Minimized windows show a real picture in previews and Alt+Tab
- A click in the screen corner opens Start, and the active app lights up on hover
- The uninstaller no longer treats characters such as `&` or `%` in its folder name as part of a command

### Changed

- The README explains what RustBar reads from notifications and why it uses keyboard and mouse hooks

## [0.1.0] - 2026-12-25

First release. Built on [Win-Lite](https://github.com/Watchdogitsme/Win-lite) 0.4.5.

### Added

- Search button next to Start
- Liquid glass popups and a Gaussian blur on the bar
- Spring-based motion, drawn on the graphics card, with closing animations
- Restart after a crash, using Windows Task Scheduler
- **Quit RustBar** in the taskbar's right-click menu
- Installer and uninstaller for the taskbar alone

### Changed

- The project is the taskbar only: File Explorer, Start menu, search and settings apps are not included
- The Task View button is hidden by default

### Fixed

- Windows asking for administrator permission can be opened from the taskbar
- The taskbar hides for fullscreen windows that Windows still marks as maximized
