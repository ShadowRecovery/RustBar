use crate::model::{EntryKind, IndexEntry, SearchResult};
use crate::search::score_match_with_spans;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteMode<'a> {
    Commands(&'a str),
    Windows(&'a str),
    Settings(&'a str),
    Clipboard(&'a str),
    Calc(&'a str),
}

/// Parses command palette prefix modes (`>`, `@`, `$`, `=`, `cb`).
pub fn parse_palette_mode(raw_query: &str) -> Option<PaletteMode<'_>> {
    let trimmed = raw_query.trim();
    if let Some(rest) = trimmed.strip_prefix('>') {
        return Some(PaletteMode::Commands(rest.trim()));
    }
    if let Some(rest) = trimmed.strip_prefix('@') {
        return Some(PaletteMode::Windows(rest.trim()));
    }
    if let Some(rest) = trimmed.strip_prefix('$') {
        return Some(PaletteMode::Settings(rest.trim()));
    }
    if let Some(rest) = trimmed.strip_prefix('=') {
        return Some(PaletteMode::Calc(rest.trim()));
    }
    if trimmed.eq_ignore_ascii_case("cb") {
        return Some(PaletteMode::Clipboard(""));
    }
    if trimmed.len() > 2
        && trimmed.is_char_boundary(2)
        && trimmed[..2].eq_ignore_ascii_case("cb")
        && trimmed.as_bytes()[2].is_ascii_whitespace()
    {
        return Some(PaletteMode::Clipboard(trimmed[2..].trim()));
    }
    None
}

#[derive(Debug, Clone, Copy)]
pub struct SettingPage {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub uri: &'static str,
    pub keywords: &'static str,
}

const SETTINGS_CATALOG: &[SettingPage] = &[
    SettingPage {
        name: "Display Settings",
        subtitle: "Resolution, scaling, refresh rate & monitors",
        uri: "ms-settings:display",
        keywords: "monitor screen resolution scaling refresh hdr",
    },
    SettingPage {
        name: "Night Light",
        subtitle: "Blue light filter & color temperature schedule",
        uri: "ms-settings:nightlight",
        keywords: "display warm blue light screen",
    },
    SettingPage {
        name: "Sound Settings",
        subtitle: "Audio output, input devices & volume mixer",
        uri: "ms-settings:sound",
        keywords: "audio speaker headphone mic microphone volume",
    },
    SettingPage {
        name: "Bluetooth & Devices",
        subtitle: "Pair & manage Bluetooth devices and peripherals",
        uri: "ms-settings:bluetooth",
        keywords: "wireless headset mouse keyboard pair",
    },
    SettingPage {
        name: "Printers & Scanners",
        subtitle: "Manage installed printers and print queues",
        uri: "ms-settings:printers",
        keywords: "print scanner hardware",
    },
    SettingPage {
        name: "Mouse Settings",
        subtitle: "Pointer speed, primary button & scrolling",
        uri: "ms-settings:mousetouchpad",
        keywords: "cursor pointer wheel",
    },
    SettingPage {
        name: "Touchpad Settings",
        subtitle: "Gestures, tap sensitivity & palm rejection",
        uri: "ms-settings:devices-touchpad",
        keywords: "trackpad gestures laptop",
    },
    SettingPage {
        name: "Network & Internet",
        subtitle: "Network status, adapters & connection settings",
        uri: "ms-settings:network",
        keywords: "internet connection dns ip",
    },
    SettingPage {
        name: "Wi-Fi Settings",
        subtitle: "Wireless networks & saved passwords",
        uri: "ms-settings:network-wifi",
        keywords: "wireless wlan hotspot",
    },
    SettingPage {
        name: "Ethernet Settings",
        subtitle: "Wired network interface & IP configuration",
        uri: "ms-settings:network-ethernet",
        keywords: "lan cable wired adapter",
    },
    SettingPage {
        name: "VPN Settings",
        subtitle: "Virtual private network connections",
        uri: "ms-settings:network-vpn",
        keywords: "tunnel wireguard",
    },
    SettingPage {
        name: "Proxy Settings",
        subtitle: "HTTP/SOCKS proxy configuration",
        uri: "ms-settings:network-proxy",
        keywords: "network pac proxy",
    },
    SettingPage {
        name: "Storage Settings",
        subtitle: "Disk space usage, cleanup & Storage Sense",
        uri: "ms-settings:storagesense",
        keywords: "disk drive space cleanup temp",
    },
    SettingPage {
        name: "Installed Apps",
        subtitle: "Uninstall, repair or modify installed apps",
        uri: "ms-settings:appsfeatures",
        keywords: "programs uninstall remove software",
    },
    SettingPage {
        name: "Default Apps",
        subtitle: "Choose default browser, mail & file handlers",
        uri: "ms-settings:defaultapps",
        keywords: "associations file type browser",
    },
    SettingPage {
        name: "Startup Apps",
        subtitle: "Manage applications launched at sign-in",
        uri: "ms-settings:startupapps",
        keywords: "boot autostart login",
    },
    SettingPage {
        name: "Windows Update",
        subtitle: "Check for OS updates & view update history",
        uri: "ms-settings:windowsupdate",
        keywords: "patch upgrade security check",
    },
    SettingPage {
        name: "Privacy & Security",
        subtitle: "Permissions, telemetry & security controls",
        uri: "ms-settings:privacy",
        keywords: "camera mic location permissions",
    },
    SettingPage {
        name: "Windows Security",
        subtitle: "Virus & threat protection, firewall & device security",
        uri: "ms-settings:windowsdefender",
        keywords: "defender antivirus firewall",
    },
    SettingPage {
        name: "Power & Battery",
        subtitle: "Sleep timeouts, power mode & battery usage",
        uri: "ms-settings:powersleep",
        keywords: "sleep screen timeout energy",
    },
    SettingPage {
        name: "Personalization",
        subtitle: "Themes, dark mode, colors & lock screen",
        uri: "ms-settings:personalization",
        keywords: "theme appearance wallpaper",
    },
    SettingPage {
        name: "Background",
        subtitle: "Desktop wallpaper & slideshow settings",
        uri: "ms-settings:personalization-background",
        keywords: "wallpaper picture",
    },
    SettingPage {
        name: "Colors & Dark Mode",
        subtitle: "Accent color, transparency & app mode",
        uri: "ms-settings:colors",
        keywords: "dark light accent transparency",
    },
    SettingPage {
        name: "Taskbar Settings",
        subtitle: "Taskbar alignment, system tray & behavior",
        uri: "ms-settings:taskbar",
        keywords: "tray widgets search autohide",
    },
    SettingPage {
        name: "Start Menu Settings",
        subtitle: "Start layout, recommendations & folders",
        uri: "ms-settings:personalization-start",
        keywords: "pins layout",
    },
    SettingPage {
        name: "Fonts",
        subtitle: "Manage installed system fonts",
        uri: "ms-settings:fonts",
        keywords: "typeface typography",
    },
    SettingPage {
        name: "Notifications",
        subtitle: "App notification banners & alerts",
        uri: "ms-settings:notifications",
        keywords: "toast alerts",
    },
    SettingPage {
        name: "Focus / Do Not Disturb",
        subtitle: "Silence notifications & focus sessions",
        uri: "ms-settings:quiethours",
        keywords: "dnd quiet hours focus",
    },
    SettingPage {
        name: "Multitasking",
        subtitle: "Window snapping, Alt+Tab & virtual desktops",
        uri: "ms-settings:multitasking",
        keywords: "snap layouts desktop",
    },
    SettingPage {
        name: "Clipboard Settings",
        subtitle: "Clipboard history & sync options",
        uri: "ms-settings:clipboard",
        keywords: "copy paste history",
    },
    SettingPage {
        name: "Accounts",
        subtitle: "Your info, sign-in options & email accounts",
        uri: "ms-settings:yourinfo",
        keywords: "user profile pin password",
    },
    SettingPage {
        name: "Time & Language",
        subtitle: "Date, time zone & automatic sync",
        uri: "ms-settings:dateandtime",
        keywords: "clock timezone ntp",
    },
    SettingPage {
        name: "Region & Format",
        subtitle: "Country, date format & regional settings",
        uri: "ms-settings:regionformatting",
        keywords: "locale currency",
    },
    SettingPage {
        name: "Accessibility",
        subtitle: "Text size, magnifier, high contrast & narrator",
        uri: "ms-settings:easeofaccess-display",
        keywords: "ease of access zoom contrast",
    },
    SettingPage {
        name: "Developer Settings",
        subtitle: "Developer Mode, sudo & terminal options",
        uri: "ms-settings:developers",
        keywords: "dev mode terminal sudo",
    },
    SettingPage {
        name: "Recovery",
        subtitle: "Reset PC, advanced startup & go back",
        uri: "ms-settings:recovery",
        keywords: "reset troubleshoot bios",
    },
    SettingPage {
        name: "About / System Info",
        subtitle: "Device specs, CPU, RAM & Windows version",
        uri: "ms-settings:about",
        keywords: "specs version ram cpu rename pc",
    },
    SettingPage {
        name: "Game Mode",
        subtitle: "Optimize PC for gaming performance",
        uri: "ms-settings:gaming-gamemode",
        keywords: "gaming fps",
    },
];

pub fn windows_settings_catalog() -> &'static [SettingPage] {
    SETTINGS_CATALOG
}

/// Fuzzy-searches the curated `ms-settings:*` catalog (`$` palette mode).
pub fn query_settings(query: &str, max_results: usize) -> Vec<SearchResult> {
    let max_results = max_results.max(1);
    let q = query.trim().to_lowercase();

    if q.is_empty() {
        return SETTINGS_CATALOG
            .iter()
            .take(max_results)
            .enumerate()
            .map(|(i, p)| SearchResult {
                entry: IndexEntry::new(p.name, p.subtitle, p.uri, EntryKind::Action),
                score: 9_000 - i as i32,
                match_indices: Vec::new(),
            })
            .collect();
    }

    let mut scored: Vec<(i32, usize, Vec<usize>)> = Vec::new();
    for (idx, page) in SETTINGS_CATALOG.iter().enumerate() {
        let search_meta = format!("{} {} {}", page.subtitle, page.keywords, page.uri).to_lowercase();
        if let Some((s, spans)) = score_match_with_spans(&q, page.name, &search_meta) {
            scored.push((s + 500, idx, spans));
        }
    }
    scored.sort_unstable_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| SETTINGS_CATALOG[a.1].name.len().cmp(&SETTINGS_CATALOG[b.1].name.len()))
    });

    scored
        .into_iter()
        .take(max_results)
        .map(|(score, idx, match_indices)| {
            let p = &SETTINGS_CATALOG[idx];
            SearchResult {
                entry: IndexEntry::new(p.name, p.subtitle, p.uri, EntryKind::Action),
                score,
                match_indices,
            }
        })
        .collect()
}

/// Builds command-palette results for `>` prefix mode (CMD, PowerShell, Terminal).
pub fn query_commands(cmd: &str, max_results: usize) -> Vec<SearchResult> {
    let max_results = max_results.max(1);
    let trimmed = cmd.trim();
    let mut out = Vec::new();

    if trimmed.is_empty() {
        let defaults = [
            ("Open Windows Terminal", "Launch wt.exe", "wt.exe"),
            ("Open PowerShell", "Launch powershell.exe", "powershell.exe"),
            ("Open Command Prompt", "Launch cmd.exe", "cmd.exe"),
        ];
        for (i, (name, sub, target)) in defaults.iter().enumerate() {
            out.push(SearchResult {
                entry: IndexEntry::new(*name, *sub, *target, EntryKind::Command),
                score: 9_000 - i as i32 * 50,
                match_indices: Vec::new(),
            });
        }
        out.truncate(max_results);
        return out;
    }

    out.push(SearchResult {
        entry: IndexEntry::new(
            format!("Run: {trimmed}"),
            "Execute command in Windows shell (CMD)",
            trimmed.to_string(),
            EntryKind::Command,
        ),
        score: 9_000,
        match_indices: Vec::new(),
    });
    out.push(SearchResult {
        entry: IndexEntry::new(
            format!("Run in PowerShell: {trimmed}"),
            "Execute in PowerShell (-NoExit)",
            format!("ps:{trimmed}"),
            EntryKind::Command,
        ),
        score: 8_900,
        match_indices: Vec::new(),
    });
    out.push(SearchResult {
        entry: IndexEntry::new(
            format!("Run in CMD (keep open): {trimmed}"),
            "Execute in cmd.exe /K",
            format!("cmdk:{trimmed}"),
            EntryKind::Command,
        ),
        score: 8_800,
        match_indices: Vec::new(),
    });
    out.push(SearchResult {
        entry: IndexEntry::new(
            "Open Windows Terminal",
            "Launch wt.exe",
            "wt.exe",
            EntryKind::Command,
        ),
        score: 8_700,
        match_indices: Vec::new(),
    });

    out.truncate(max_results);
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd_raw: isize,
    pub title: String,
    pub process_name: String,
    pub exe_path: String,
}

/// Fuzzy-searches an enumerated list of open windows (`@` palette mode).
pub fn query_windows(windows: &[WindowInfo], query: &str, max_results: usize) -> Vec<SearchResult> {
    let max_results = max_results.max(1);
    let q = query.trim().to_lowercase();

    let make_entry = |w: &WindowInfo| {
        let sub = if w.process_name.is_empty() {
            "Switch to open window".to_string()
        } else {
            format!("{} — Switch to open window", w.process_name)
        };
        let target = format!("hwnd:{}|{}", w.hwnd_raw, w.exe_path);
        IndexEntry::new(w.title.clone(), sub, target, EntryKind::Window)
    };

    if q.is_empty() {
        return windows
            .iter()
            .take(max_results)
            .enumerate()
            .map(|(i, w)| SearchResult {
                entry: make_entry(w),
                score: 9_000 - i as i32,
                match_indices: Vec::new(),
            })
            .collect();
    }

    let mut scored: Vec<(i32, usize, Vec<usize>)> = Vec::new();
    for (idx, w) in windows.iter().enumerate() {
        let proc_low = w.process_name.to_lowercase();
        if let Some((s, spans)) = score_match_with_spans(&q, &w.title, &proc_low) {
            scored.push((s + 500, idx, spans));
        }
    }
    scored.sort_unstable_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| windows[a.1].title.len().cmp(&windows[b.1].title.len()))
    });

    scored
        .into_iter()
        .take(max_results)
        .map(|(score, idx, match_indices)| SearchResult {
            entry: make_entry(&windows[idx]),
            score,
            match_indices,
        })
        .collect()
}

#[cfg(windows)]
pub mod win {
    use super::WindowInfo;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::path::Path;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetForegroundWindow,
        GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow, ShowWindow, ASFW_ANY,
        GWL_EXSTYLE, SW_RESTORE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    struct EnumState {
        exclude_hwnd: isize,
        out: Vec<WindowInfo>,
    }

    unsafe extern "system" fn enum_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam.0 as *mut EnumState);
        if hwnd.0 as isize == state.exclude_hwnd {
            return BOOL(1);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }

        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
            return BOOL(1);
        }

        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return BOOL(1);
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (title_len as usize) + 2];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..copied as usize]).trim().to_string();
        if title.is_empty() || title == "Program Manager" {
            return BOOL(1);
        }

        let (process_name, exe_path) = query_window_process(hwnd);
        state.out.push(WindowInfo {
            hwnd_raw: hwnd.0 as isize,
            title,
            process_name,
            exe_path,
        });
        BOOL(1)
    }

    unsafe fn query_window_process(hwnd: HWND) -> (String, String) {
        let mut pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return (String::new(), String::new());
        }
        let Ok(hproc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (String::new(), String::new());
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            hproc,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(hproc);
        if !ok || len == 0 {
            return (String::new(), String::new());
        }
        let exe_path = String::from_utf16_lossy(&buf[..len as usize]);
        let process_name = Path::new(&exe_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        (process_name, exe_path)
    }

    /// Enumerates visible top-level windows with titles (excluding `exclude_hwnd`).
    pub fn enumerate_open_windows(exclude_hwnd: isize) -> Vec<WindowInfo> {
        let mut state = EnumState {
            exclude_hwnd,
            out: Vec::with_capacity(32),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_window_cb),
                LPARAM(&mut state as *mut EnumState as isize),
            );
        }
        state.out
    }

    /// Restores (if minimized) and activates a window identified by `hwnd:<raw>|<exe>`.
    pub fn activate_window(launch_target: &str) {
        let raw_part = launch_target
            .strip_prefix("hwnd:")
            .unwrap_or(launch_target)
            .split('|')
            .next()
            .unwrap_or("");
        let Ok(raw) = raw_part.trim().parse::<isize>() else {
            return;
        };
        if raw == 0 {
            return;
        }
        let hwnd = HWND(raw as *mut c_void);
        unsafe {
            if !IsWindow(hwnd).as_bool() {
                return;
            }
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, None)
            } else {
                0
            };
            let attached = fg_tid != 0
                && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_palette_prefixes() {
        assert_eq!(parse_palette_mode("> ipconfig"), Some(PaletteMode::Commands("ipconfig")));
        assert_eq!(parse_palette_mode(">"), Some(PaletteMode::Commands("")));
        assert_eq!(parse_palette_mode("@code"), Some(PaletteMode::Windows("code")));
        assert_eq!(parse_palette_mode("  @  "), Some(PaletteMode::Windows("")));
        assert_eq!(parse_palette_mode("$display"), Some(PaletteMode::Settings("display")));
        assert_eq!(parse_palette_mode("$"), Some(PaletteMode::Settings("")));
        assert_eq!(parse_palette_mode("=10 kg to lb"), Some(PaletteMode::Calc("10 kg to lb")));
        assert_eq!(parse_palette_mode("cb"), Some(PaletteMode::Clipboard("")));
        assert_eq!(parse_palette_mode("CB cargo"), Some(PaletteMode::Clipboard("cargo")));
        // Normal queries starting with "cb" without whitespace separator must NOT trigger clipboard mode
        assert_eq!(parse_palette_mode("cbrt"), None);
        assert_eq!(parse_palette_mode("notepad"), None);
    }

    #[test]
    fn settings_catalog_fuzzy_searches_and_highlights() {
        let all = query_settings("", 10);
        assert_eq!(all.len(), 10);
        assert!(all.iter().all(|r| r.entry.launch_target.starts_with("ms-settings:")));

        let disp = query_settings("disp", 5);
        assert_eq!(disp[0].entry.name, "Display Settings");
        assert_eq!(disp[0].entry.launch_target, "ms-settings:display");
        assert_eq!(disp[0].match_indices, vec![0, 1, 2, 3]);

        let wu = query_settings("wu", 5);
        assert_eq!(wu[0].entry.name, "Windows Update");
        assert_eq!(wu[0].match_indices, vec![0, 8]);
    }

    #[test]
    fn commands_palette_preserves_cmd_and_offers_powershell() {
        let empty = query_commands("", 8);
        assert_eq!(empty.len(), 3);
        assert_eq!(empty[0].entry.kind, EntryKind::Command);

        let res = query_commands("Get-Process", 8);
        assert_eq!(res[0].entry.launch_target, "Get-Process");
        assert!(res.iter().any(|r| r.entry.launch_target == "ps:Get-Process"));
    }

    #[test]
    fn windows_palette_filters_and_encodes_hwnd() {
        let wins = vec![
            WindowInfo {
                hwnd_raw: 101,
                title: "Visual Studio Code".into(),
                process_name: "Code.exe".into(),
                exe_path: "C:\\Code.exe".into(),
            },
            WindowInfo {
                hwnd_raw: 202,
                title: "Windows Terminal".into(),
                process_name: "WindowsTerminal.exe".into(),
                exe_path: "C:\\wt.exe".into(),
            },
        ];

        let all = query_windows(&wins, "", 8);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].entry.kind, EntryKind::Window);
        assert_eq!(all[0].entry.launch_target, "hwnd:101|C:\\Code.exe");

        let filtered = query_windows(&wins, "wt", 8);
        assert_eq!(filtered[0].entry.name, "Windows Terminal");
        assert_eq!(filtered[0].match_indices, vec![0, 8]);
    }
}
