use crate::config::PinnedApp;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowEntry {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub exe_path: String,
    pub app_key: String,
    pub is_minimized: bool,
    pub is_active: bool,
    pub is_flashing: bool,
    pub monitor_id: isize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarItem {
    pub key: String,
    pub name: String,
    pub pinned: Option<PinnedApp>,
    pub windows: Vec<WindowEntry>,
    pub is_active: bool,
    pub is_flashing: bool,
}

impl TaskbarItem {
    pub fn icon_source(&self) -> Option<&str> {
        if let Some(pin) = &self.pinned {
            if !pin.icon_path.is_empty() {
                return Some(pin.icon_path.as_str());
            }
            if !pin.target.is_empty() {
                return Some(pin.target.as_str());
            }
        }
        self.windows
            .first()
            .map(|w| w.exe_path.as_str())
            .filter(|s| !s.is_empty())
    }

    pub fn primary_hwnd(&self) -> Option<isize> {
        self.windows
            .iter()
            .find(|w| w.is_active)
            .or_else(|| self.windows.first())
            .map(|w| w.hwnd)
    }
}

/// Merges pinned shortcuts with currently running top-level windows.
/// Pinned items keep their user-defined order and absorb matching open windows; unpinned running
/// apps are grouped by `app_key` and appended in order of first appearance.
pub fn merge_pins_and_windows(pins: &[PinnedApp], windows: &[WindowEntry]) -> Vec<TaskbarItem> {
    let mut grouped: HashMap<String, Vec<WindowEntry>> = HashMap::new();
    let mut extra_order: Vec<String> = Vec::new();

    for w in windows {
        let key = if w.app_key.is_empty() {
            format!("hwnd:{}", w.hwnd)
        } else {
            w.app_key.clone()
        };
        if !grouped.contains_key(&key) {
            extra_order.push(key.clone());
        }
        grouped.entry(key).or_default().push(w.clone());
    }

    let mut out = Vec::with_capacity(pins.len() + extra_order.len());
    let mut consumed = std::collections::HashSet::new();

    for pin in pins {
        let wins = grouped.remove(&pin.id).unwrap_or_default();
        consumed.insert(pin.id.clone());
        let is_active = wins.iter().any(|w| w.is_active);
        let is_flashing = wins.iter().any(|w| w.is_flashing);
        out.push(TaskbarItem {
            key: pin.id.clone(),
            name: pin.name.clone(),
            pinned: Some(pin.clone()),
            windows: wins,
            is_active,
            is_flashing,
        });
    }

    for key in extra_order {
        if consumed.contains(&key) {
            continue;
        }
        if let Some(wins) = grouped.remove(&key) {
            let is_active = wins.iter().any(|w| w.is_active);
            let is_flashing = wins.iter().any(|w| w.is_flashing);
            let name = wins
                .first()
                .map(|w| {
                    let fallback = if !w.title.is_empty() {
                        w.title.as_str()
                    } else {
                        key.as_str()
                    };
                    friendly_app_name(&w.exe_path, fallback)
                })
                .unwrap_or_else(|| key.clone());
            out.push(TaskbarItem {
                key,
                name,
                pinned: None,
                windows: wins,
                is_active,
                is_flashing,
            });
        }
    }

    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiStatus {
    pub available: bool,
    pub connected: bool,
    pub ssid: String,
    pub signal_quality: u8,
}

impl Default for WifiStatus {
    fn default() -> Self {
        Self {
            available: false,
            connected: false,
            ssid: String::new(),
            signal_quality: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioStatus {
    pub available: bool,
    pub volume_pct: u8,
    pub muted: bool,
    pub device_name: String,
}

impl Default for AudioStatus {
    fn default() -> Self {
        Self {
            available: false,
            volume_pct: 50,
            muted: false,
            device_name: "Speakers".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryStatus {
    pub present: bool,
    pub on_ac: bool,
    pub charging: bool,
    pub percent: u8,
    pub battery_saver: bool,
    pub remaining_secs: Option<u32>,
}

impl Default for BatteryStatus {
    fn default() -> Self {
        Self {
            present: false,
            on_ac: true,
            charging: false,
            percent: 100,
            battery_saver: false,
            remaining_secs: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardLayoutInfo {
    pub hkl: isize,
    pub lang_short: String,
    pub region_short: String,
    pub display_name: String,
}

impl Default for KeyboardLayoutInfo {
    fn default() -> Self {
        Self {
            hkl: 0,
            lang_short: "ENG".to_string(),
            region_short: "US".to_string(),
            display_name: "English (United States)".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    PowerSaver,
    Balanced,
    HighPerformance,
}

impl PowerMode {
    pub fn label(self) -> &'static str {
        match self {
            PowerMode::PowerSaver => "Power Saver",
            PowerMode::Balanced => "Balanced",
            PowerMode::HighPerformance => "Best Perf",
        }
    }

    pub fn next(self) -> Self {
        match self {
            PowerMode::PowerSaver => PowerMode::Balanced,
            PowerMode::Balanced => PowerMode::HighPerformance,
            PowerMode::HighPerformance => PowerMode::PowerSaver,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayEntrySource {
    Server,
    Uia,
    #[default]
    Registry,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayAppEntry {
    pub key: String,
    pub name: String,
    pub exe_path: String,
    pub is_promoted: bool,
    pub running_pid: Option<u32>,
    pub uid: u32,
    pub owner_hwnd: isize,
    pub callback_msg: u32,
    pub version: u32,
    pub uia_runtime_id: Option<Vec<i32>>,
    pub tooltip: String,
    pub icon_revision: u64,
    pub source: TrayEntrySource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationSource {
    WinRt,
    TrayBalloon,
    FocusTimer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationEntry {
    pub id: u64,
    pub winrt_id: Option<u32>,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub time_label: String,
    pub source: NotificationSource,
}

/// Maps an executable path (or filename) to a clean human-readable app name, falling back to
/// `fallback_title` when `exe_path` is empty.
pub fn friendly_app_name(exe_path: &str, fallback_title: &str) -> String {
    let trimmed = exe_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return fallback_title.to_string();
    }
    let file_part = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let stem = if file_part.len() > 4
        && file_part[file_part.len() - 4..].eq_ignore_ascii_case(".exe")
    {
        &file_part[..file_part.len() - 4]
    } else {
        file_part
    };
    let stem = stem.trim();
    if stem.is_empty() {
        return fallback_title.to_string();
    }
    let mapped = match stem.to_ascii_lowercase().as_str() {
        "chrome" => Some("Google Chrome"),
        "msedge" => Some("Microsoft Edge"),
        "firefox" => Some("Firefox"),
        "code" => Some("Visual Studio Code"),
        "wt" | "windowsterminal" => Some("Terminal"),
        "rust-explorer" => Some("Rust Explorer"),
        "win-lite-settings" => Some("Win-Lite Settings"),
        "quicksearch" => Some("QuickSearch"),
        "notepad" => Some("Notepad"),
        "discord" => Some("Discord"),
        "spotify" => Some("Spotify"),
        "slack" => Some("Slack"),
        "steam" => Some("Steam"),
        "taskmgr" => Some("Task Manager"),
        "calc" | "calculatorapp" => Some("Calculator"),
        "mspaint" => Some("Paint"),
        "cmd" => Some("Command Prompt"),
        "powershell" | "pwsh" => Some("PowerShell"),
        _ => None,
    };
    if let Some(name) = mapped {
        return name.to_string();
    }

    let words: Vec<String> = stem
        .split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        fallback_title.to_string()
    } else {
        words.join(" ")
    }
}

/// Splits tray entries into `(promoted_bar_icons, overflow_icons)`, honoring user overrides and
/// the `max_promoted` cap. Excess promoted entries spill into overflow.
pub fn partition_tray_entries(
    entries: &[TrayAppEntry],
    prefs: &crate::config::TrayPrefs,
    max_promoted: usize,
    show_promoted: bool,
) -> (Vec<TrayAppEntry>, Vec<TrayAppEntry>) {
    let mut promoted = Vec::new();
    let mut overflow = Vec::new();
    for entry in entries {
        let wants_promoted = prefs
            .is_promoted_override(&entry.key)
            .unwrap_or(entry.is_promoted);
        if show_promoted && wants_promoted && promoted.len() < max_promoted {
            promoted.push(entry.clone());
        } else {
            overflow.push(entry.clone());
        }
    }
    (promoted, overflow)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkEntry {
    pub ssid: String,
    pub signal_quality: u8,
    pub secured: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppAudioSession {
    pub pid: u32,
    pub name: String,
    pub volume_pct: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayTopology {
    Internal,
    Clone,
    Extend,
    External,
}

#[derive(Debug, Clone, Default)]
pub struct SystemStatusSnapshot {
    pub wifi: WifiStatus,
    pub bluetooth_on: bool,
    pub airplane_mode: bool,
    pub night_light_on: bool,
    pub hotspot_on: bool,
    pub audio: AudioStatus,
    pub battery: BatteryStatus,
    pub brightness_pct: Option<u8>,
    pub power_mode: Option<PowerMode>,
    pub keyboard: KeyboardLayoutInfo,
    pub memory_used_pct: u8,
    pub memory_used_gb: f32,
    pub memory_total_gb: f32,
}

pub fn format_clock_time(
    hour24: u16,
    minute: u16,
    second: u16,
    use_24h: bool,
    show_seconds: bool,
) -> String {
    if use_24h {
        if show_seconds {
            format!("{hour24:02}:{minute:02}:{second:02}")
        } else {
            format!("{hour24:02}:{minute:02}")
        }
    } else {
        let suffix = if hour24 >= 12 { "PM" } else { "AM" };
        let h12 = match hour24 % 12 {
            0 => 12,
            h => h,
        };
        if show_seconds {
            format!("{h12}:{minute:02}:{second:02} {suffix}")
        } else {
            format!("{h12}:{minute:02} {suffix}")
        }
    }
}

pub fn format_short_date(year: u16, month: u16, day: u16) -> String {
    format!("{month}/{day}/{year}")
}

/// Returns a Segoe Fluent Icons glyph for Wi-Fi state.
pub fn wifi_glyph(wifi: &WifiStatus) -> &'static str {
    if !wifi.available || !wifi.connected {
        "\u{F384}" // Globe / disconnected
    } else if wifi.signal_quality >= 75 {
        "\u{E701}" // Full Wi-Fi bars
    } else if wifi.signal_quality >= 40 {
        "\u{E874}" // 3-bar Wi-Fi
    } else if wifi.signal_quality > 0 {
        "\u{E873}" // 2-bar Wi-Fi
    } else {
        "\u{E872}" // 1-bar Wi-Fi
    }
}

/// Returns a Segoe Fluent Icons glyph for audio volume/mute state.
pub fn volume_glyph(audio: &AudioStatus) -> &'static str {
    if audio.muted || audio.volume_pct == 0 {
        "\u{E74F}" // Mute
    } else if audio.volume_pct < 33 {
        "\u{E993}" // Volume 1
    } else if audio.volume_pct < 66 {
        "\u{E994}" // Volume 2
    } else {
        "\u{E767}" // Volume 3
    }
}

/// Returns a Segoe Fluent Icons glyph for battery charge/AC state.
pub fn battery_glyph(bat: &BatteryStatus) -> &'static str {
    if !bat.present {
        return "\u{EA16}"; // Power / AC desktop
    }
    if bat.charging {
        return match bat.percent {
            95..=100 => "\u{EA93}",
            70..=94 => "\u{EBBA}",
            40..=69 => "\u{EBB7}",
            15..=39 => "\u{EBB4}",
            _ => "\u{EBB2}",
        };
    }
    if bat.battery_saver {
        return "\u{EBC0}";
    }
    match bat.percent {
        95..=100 => "\u{EBA0}",
        80..=94 => "\u{EBAC}",
        60..=79 => "\u{EBAA}",
        40..=59 => "\u{EBA8}",
        20..=39 => "\u{EBA5}",
        _ => "\u{EBA2}",
    }
}

pub fn battery_summary(bat: &BatteryStatus) -> String {
    if !bat.present {
        return "AC Power".to_string();
    }
    let state = if bat.charging {
        "Charging"
    } else if bat.on_ac {
        "Plugged in"
    } else if let Some(secs) = bat.remaining_secs {
        let mins = secs / 60;
        let h = mins / 60;
        let m = mins % 60;
        return format!("{}% ({}h {}m)", bat.percent, h, m);
    } else {
        "On battery"
    };
    format!("{}% · {}", bat.percent, state)
}

/// Returns `true` only for genuinely hidden background/minimized tray apps (excluding shell hosts,
/// promoted visible icons, and apps that already have a visible taskbar window).
pub fn should_show_in_hidden_tray(
    key: &str,
    is_promoted: bool,
    visible_app_keys: &std::collections::HashSet<String>,
) -> bool {
    let k = key.trim().to_ascii_lowercase();
    if k.is_empty() || is_promoted || visible_app_keys.contains(&k) {
        return false;
    }
    const SHELL_HOSTS: &[&str] = &[
        "explorer",
        "rust-explorer",
        "rust-taskbar",
        "shellexperiencehost",
        "startmenuexperiencehost",
        "searchhost",
        "textinputhost",
        "applicationframehost",
        "runtimebroker",
        "systemsettings",
        "sihost",
        "dwm",
        "ctfmon",
    ];
    !SHELL_HOSTS.contains(&k.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str, name: &str) -> PinnedApp {
        PinnedApp {
            id: id.into(),
            name: name.into(),
            target: format!("{id}.exe"),
            args: String::new(),
            icon_path: String::new(),
            aumid: None,
        }
    }

    fn win(hwnd: isize, key: &str, title: &str, active: bool) -> WindowEntry {
        WindowEntry {
            hwnd,
            pid: hwnd as u32 * 10,
            title: title.into(),
            exe_path: format!("C:\\Apps\\{key}.exe"),
            app_key: key.into(),
            is_minimized: false,
            is_active: active,
            is_flashing: false,
            monitor_id: 1,
        }
    }

    #[test]
    fn merges_windows_into_pinned_slots_and_groups_unpinned() {
        let pins = vec![pin("chrome", "Chrome"), pin("code", "VS Code")];
        let windows = vec![
            win(1, "chrome", "Tab 1", false),
            win(2, "notepad", "Notes.txt", true),
            win(3, "chrome", "Tab 2", false),
            win(4, "notepad", "Todo.txt", false),
        ];

        let items = merge_pins_and_windows(&pins, &windows);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].key, "chrome");
        assert_eq!(items[0].windows.len(), 2);
        assert!(!items[0].is_active);
        assert_eq!(items[1].key, "code");
        assert!(items[1].windows.is_empty());
        assert_eq!(items[2].key, "notepad");
        assert_eq!(items[2].windows.len(), 2);
        assert!(items[2].is_active);
        assert_eq!(items[2].primary_hwnd(), Some(2));
    }

    #[test]
    fn formats_clock_and_date() {
        assert_eq!(format_clock_time(0, 5, 9, false, false), "12:05 AM");
        assert_eq!(format_clock_time(16, 11, 0, false, false), "4:11 PM");
        assert_eq!(format_clock_time(16, 11, 7, true, true), "16:11:07");
        assert_eq!(format_short_date(2026, 12, 17), "12/17/2026");
    }

    #[test]
    fn selects_expected_tray_glyphs() {
        let muted = AudioStatus {
            available: true,
            volume_pct: 60,
            muted: true,
            device_name: "Spk".into(),
        };
        assert_eq!(volume_glyph(&muted), "\u{E74F}");

        let loud = AudioStatus {
            muted: false,
            volume_pct: 80,
            ..muted
        };
        assert_eq!(volume_glyph(&loud), "\u{E767}");

        let bat = BatteryStatus {
            present: true,
            on_ac: false,
            charging: false,
            percent: 75,
            battery_saver: false,
            remaining_secs: Some(5400),
        };
        assert_eq!(battery_summary(&bat), "75% (1h 30m)");
    }

    #[test]
    fn cycles_power_modes_and_selects_wifi_battery_glyphs() {
        assert_eq!(PowerMode::PowerSaver.next(), PowerMode::Balanced);
        assert_eq!(PowerMode::Balanced.next(), PowerMode::HighPerformance);
        assert_eq!(PowerMode::HighPerformance.next(), PowerMode::PowerSaver);

        let wifi_off = WifiStatus::default();
        assert_eq!(wifi_glyph(&wifi_off), "\u{F384}");
        assert_ne!(wifi_glyph(&wifi_off), "\u{E704}");
        let wifi_strong = WifiStatus {
            available: true,
            connected: true,
            ssid: "Home".into(),
            signal_quality: 90,
        };
        assert_eq!(wifi_glyph(&wifi_strong), "\u{E701}");
        let wifi_med = WifiStatus {
            signal_quality: 55,
            ..wifi_strong.clone()
        };
        assert_eq!(wifi_glyph(&wifi_med), "\u{E874}");

        let desktop_ac = BatteryStatus::default();
        assert_eq!(battery_glyph(&desktop_ac), "\u{EA16}");
        assert_eq!(battery_summary(&desktop_ac), "AC Power");
    }

    #[test]
    fn hidden_tray_filter_excludes_shell_promoted_and_visible_apps() {
        let visible: std::collections::HashSet<String> = ["sampleapp".to_string()]
            .into_iter()
            .collect();
        assert!(should_show_in_hidden_tray("sampleapphelper", false, &visible));
        assert!(should_show_in_hidden_tray("discord", false, &visible));
        assert!(!should_show_in_hidden_tray("sampleapp", false, &visible));
        assert!(!should_show_in_hidden_tray("discord", true, &visible));
        assert!(!should_show_in_hidden_tray("explorer", false, &visible));
        assert!(!should_show_in_hidden_tray("rust-explorer", false, &visible));
        assert!(!should_show_in_hidden_tray("rust-taskbar", false, &visible));
        assert!(!should_show_in_hidden_tray("", false, &visible));
    }

    #[test]
    fn friendly_app_name_maps_known_and_title_cases_unknown() {
        assert_eq!(
            friendly_app_name(r"C:\Program Files\Google\Chrome\chrome.exe", "Tab"),
            "Google Chrome"
        );
        assert_eq!(friendly_app_name(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", ""), "PowerShell");
        assert_eq!(friendly_app_name(r"C:\Tools\my-cool_app.exe", "Fallback"), "My Cool App");
        assert_eq!(friendly_app_name("", "Window Title"), "Window Title");
        assert_eq!(friendly_app_name("wt.exe", ""), "Terminal");
        assert_eq!(friendly_app_name("rust-explorer.exe", ""), "Rust Explorer");
    }

    #[test]
    fn merge_uses_friendly_app_name_for_unpinned_windows() {
        let windows = vec![win(10, "notepad", "Scratch.txt", true)];
        let items = merge_pins_and_windows(&[], &windows);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Notepad");
    }

    #[test]
    fn partition_tray_entries_respects_overrides_flag_and_cap() {
        let mk = |key: &str, is_promoted: bool| TrayAppEntry {
            key: key.into(),
            name: key.into(),
            is_promoted,
            ..TrayAppEntry::default()
        };
        let entries = vec![
            mk("discord", true),
            mk("spotify", true),
            mk("steam", true),
            mk("slack", false),
        ];
        let mut prefs = crate::config::TrayPrefs::default();
        prefs.set_promoted("discord", false);
        prefs.set_promoted("slack", true);

        // Promoted order: spotify, steam, slack -> capped at 2 -> slack spills to overflow.
        let (promoted, overflow) = partition_tray_entries(&entries, &prefs, 2, true);
        let p_keys: Vec<_> = promoted.iter().map(|e| e.key.as_str()).collect();
        let o_keys: Vec<_> = overflow.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(p_keys, vec!["spotify", "steam"]);
        assert_eq!(o_keys, vec!["discord", "slack"]);

        // When show_promoted is false, all go to overflow.
        let (promoted2, overflow2) = partition_tray_entries(&entries, &prefs, 5, false);
        assert!(promoted2.is_empty());
        assert_eq!(overflow2.len(), 4);
    }
}
