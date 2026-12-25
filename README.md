<img src="assets/icon.png" width="96" alt="RustBar icon">

# RustBar: a lightweight taskbar for Windows 11

**A free, open-source Windows 11 taskbar replacement written in Rust. One small native program with a blurred bar, glass popups, smooth spring animations and a built-in lofi radio.**

[![CI](https://github.com/ShadowRecovery/RustBar/actions/workflows/ci.yml/badge.svg)](https://github.com/ShadowRecovery/RustBar/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ShadowRecovery/RustBar)](https://github.com/ShadowRecovery/RustBar/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> RustBar is experimental. It replaces part of the Windows shell, so read [Good to know](#good-to-know) first.

## Why RustBar

- **Lightweight:** a 2 MB installer, native Win32 and Direct2D, no Electron and no web view
- **A real replacement:** it draws its own taskbar instead of restyling the Windows one, as tools such as TranslucentTB do
- **Private and free:** MIT licensed, no telemetry, no account, no administrator rights

## Features

- **Start menu and search:** press the Windows key for pinned apps, app folders, file search, a calculator and more
- **Taskbar:** Start and search buttons, pinned and running apps with window previews, drag to reorder, multiple monitors, hides itself for fullscreen apps, optional auto-hide
- **Built-in radio:** ten stations in one click, with automatic reconnecting, alongside controls for whatever else is playing
- **Look:** plain Gaussian blur on the bar, liquid glass popups, content that fades at scroll edges instead of being cut off
- **Motion:** spring-based opening and closing, gliding icons, drawn on the graphics card
- **Quick settings:** Wi-Fi, Bluetooth, power mode, themes, audio mixer, volume and monitor brightness
- **Also:** notification center, calendar with a focus timer, hidden tray icons, volume overlay, `Alt+Tab` and `Win+Tab` replacements

## Install

1. Download `RustBar-Setup.exe` from the [latest release](https://github.com/ShadowRecovery/RustBar/releases/latest).
2. Run it. The installer is not code-signed, so Windows SmartScreen asks you to confirm: **More info**, then **Run anyway**.
3. Choose whether RustBar starts with Windows and restarts after a crash, then click **Install**.

It installs for your account only, in `%LOCALAPPDATA%\RustBar`. No administrator rights are needed. Each release lists the installer's SHA-256 in `SHA256SUMS.txt`.

**Requirements:** Windows 11, 64-bit.

## Using it

| Do this | To |
| --- | --- |
| Press the Windows key, or click Start | Open the RustBar Start menu |
| Click search, or press `Alt`+`Space` | Search apps, files and settings |
| Right-click Start | Terminal, Task Manager, Run, lock, restart, shut down |
| Right-click an empty part of the bar | Task Manager, show or hide the music player, auto-hide, **Quit RustBar** |
| Click the music button | Play the radio |
| `Win`+`1` to `0` | Open or switch to the first ten apps |
| `Ctrl`+`Shift`+click an app | Run it as administrator |
| Right-click an app | Recent files, pin, close or **End task** |
| Drop files onto an app | Open them in it |

**Quit RustBar** brings the Windows taskbar back. If the taskbar ever stays hidden, run:

```powershell
& "$env:LOCALAPPDATA\RustBar\bin\rustbar.exe" --restore-native
```

## Configuration

RustBar writes `%LOCALAPPDATA%\RustBar\config.toml` on first run. Restart RustBar after editing it.

| Setting | Default | Meaning |
| --- | --- | --- |
| `position` | `"bottom"` | `"bottom"` or `"top"` |
| `alignment` | `"center"` | `"center"` or `"left"` |
| `height_px` | `48` | Height of the bar, 36 to 72 |
| `show_search` | `true` | Search button |
| `show_task_view` | `false` | Task View button |
| `show_media_player` | `true` | Music player and radio |
| `auto_hide` | `false` | Hide the bar until the pointer reaches the edge |
| `replace_alt_tab` | `true` | Use RustBar's `Alt+Tab` |
| `replace_task_view` | `true` | Use RustBar's `Win+Tab` |
| `freeze_widgets` | `true` | Suspend Windows Widgets while RustBar runs |
| `custom_explorer` | `""` | Path of a file manager to use instead of Explorer |
| `custom_launcher` | `""` | Path of a launcher for the Start and search buttons |

To turn the glass effect off, create an empty file at `%LOCALAPPDATA%\RustBar\glass.off`.

## Uninstall

Use **Settings > Apps > Installed apps > RustBar**, or **Uninstall RustBar** in the Start menu. It brings back the Windows taskbar and removes the startup entry, the restart task and the shortcuts. Your settings and pins are kept unless you ask to remove them.

<details>
<summary>Silent install and uninstall</summary>

```powershell
.\RustBar-Setup.exe --silent [--dir <folder>] [--no-autostart] [--no-keep-running] [--no-launch] [--lang <code>]
.\RustBar-Setup.exe --uninstall --silent [--remove-data]
```

</details>

## Build from source

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with the **Desktop development with C++** workload, which includes the Windows SDK.

```powershell
git clone https://github.com/ShadowRecovery/RustBar
cd RustBar
cargo build --release -p rustbar -p rustbar-start
cargo build --release -p rustbar-setup
```

Build in that order: the installer packs the `rustbar.exe` built by the first command. Both land in `target\release`. Run the tests with `cargo test --release`.

| Folder | Holds |
| --- | --- |
| `taskbar/` | The taskbar |
| `start/` | The Start menu and search |
| `core/` | Drawing, glass, motion and Win32 helpers |
| `setup/` | The installer and uninstaller |

## Good to know

- **What it changes:** RustBar hides the Windows taskbar while it runs, installs a keyboard hook for `Alt+Tab` and `Win+Tab`, and suspends Widgets. Quitting undoes these.
- **Privacy:** there is no telemetry. It goes online only to play the radio station you choose.
- **Notifications:** to show them in its notification center, RustBar may read the Windows notification database. It works on a temporary copy, which it deletes straight after reading. Nothing is sent anywhere.
- **Input hooks:** a keyboard hook provides `Alt+Tab` and `Win+Tab`. A mouse hook, active for popups, closes them when you click elsewhere. Keys and clicks are not recorded.
- **Radio:** the stations belong to their broadcasters and can change or go offline. They are not covered by this project's licence.
- **Antivirus:** unsigned programs that hook the keyboard and hide the taskbar can be flagged. The full source is here to check, and you can build it yourself.
- **Languages:** the installer comes in eight languages. The taskbar is mostly English.
- **Testing:** developed and tested on 64-bit Windows 11. Other versions are untested.

## FAQ

**Is there a lightweight taskbar for Windows 11?**
RustBar is one: a native Rust replacement for the taskbar and Start menu, in a 2 MB installer.

**Can it make the taskbar blurred or transparent?**
RustBar draws its own bar with a Gaussian blur. If you only want to restyle the Windows taskbar, a tool such as TranslucentTB suits you better.

**Can I get my Windows taskbar back?**
Yes. Choose **Quit RustBar** or uninstall it.

## Contributing

Bug reports and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## Credits

RustBar is built on [Win-Lite](https://github.com/Watchdogitsme/Win-lite) by [Watchdogitsme](https://github.com/Watchdogitsme), who wrote the original taskbar, Start menu and search, shared renderer and installer. RustBar redesigns the taskbar's look and motion and packages it on its own. The original commit history is kept.

## License

[MIT](LICENSE). Copyright (c) 2026 ShadowRecovery and Watchdogitsme.
