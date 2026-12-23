use serde::{Deserialize, Serialize};

/// Category of an indexed or dynamic search result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntryKind {
    App,
    UwpApp,
    File,
    Dir,
    Recent,
    Action,
    Calc,
    Command,
    Url,
    WebSearch,
    Window,
    Clipboard,
}

impl EntryKind {
    /// Short uppercase badge label rendered in the result list.
    pub fn badge(self) -> &'static str {
        match self {
            EntryKind::App => "APP",
            EntryKind::UwpApp => "UWP",
            EntryKind::File => "FILE",
            EntryKind::Dir => "DIR",
            EntryKind::Recent => "REC",
            EntryKind::Action => "SYS",
            EntryKind::Calc => "CALC",
            EntryKind::Command => "CMD",
            EntryKind::Url => "URL",
            EntryKind::WebSearch => "WEB",
            EntryKind::Window => "WIN",
            EntryKind::Clipboard => "CLIP",
        }
    }

    /// Type priority boost applied during search ranking.
    pub fn rank_boost(self) -> i32 {
        match self {
            EntryKind::App | EntryKind::UwpApp => 180,
            EntryKind::Action => 150,
            EntryKind::Recent => 45,
            EntryKind::Dir => 25,
            EntryKind::File => 0,
            EntryKind::Calc => 2000,
            EntryKind::Command | EntryKind::Url | EntryKind::Window | EntryKind::Clipboard => 500,
            EntryKind::WebSearch => -500,
        }
    }
}

/// Single indexed item stored in memory with precomputed lowercase strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub name: String,
    pub name_lower: String,
    pub subtitle: String,
    pub path_lower: String,
    pub launch_target: String,
    pub kind: EntryKind,
    pub mru_key: String,
}

impl IndexEntry {
    pub fn new(
        name: impl Into<String>,
        subtitle: impl Into<String>,
        launch_target: impl Into<String>,
        kind: EntryKind,
    ) -> Self {
        let name = name.into();
        let subtitle = subtitle.into();
        let launch_target = launch_target.into();
        let name_lower = name.to_lowercase();
        let path_lower = subtitle.to_lowercase();
        let mru_key = format!("{:?}:{}", kind, launch_target.to_lowercase());
        Self {
            name,
            name_lower,
            subtitle,
            path_lower,
            launch_target,
            kind,
            mru_key,
        }
    }
}

/// Scored result returned by `SearchIndex::query`.
#[derive(Debug, Clone)]
pub struct SearchResult {
    pub entry: IndexEntry,
    pub score: i32,
    /// Character indices in `entry.name` that matched the query (for UI highlight spans).
    pub match_indices: Vec<usize>,
}

/// Returns `true` for secondary, system, admin, helper, doc, updater, or duplicate raw `.exe`
/// app entries that are tucked behind the Start Menu "All apps" eye toggle by default.
/// Search and Spotlight always search all indexed apps regardless of this filter.
pub fn is_secondary_app(entry: &IndexEntry) -> bool {
    if !matches!(entry.kind, EntryKind::App | EntryKind::UwpApp) {
        return false;
    }
    let nl = entry.name_lower.trim();
    if matches!(
        nl,
        "rust explorer" | "quicksearch" | "win-lite settings" | "rust taskbar"
    ) {
        return false;
    }

    let tgt = entry.launch_target.to_ascii_lowercase();
    if entry.kind == EntryKind::App && (tgt.ends_with(".exe") || tgt.ends_with(".url")) {
        return true;
    }
    if entry.kind == EntryKind::UwpApp && tgt.starts_with('{') {
        const GUID_NOISE: &[&str] = &[
            ".chm", ".msc", ".hlp", "dfrgui", "recoverydrive", "msinfo", "cleanmgr", "regedit",
            "cmd.exe", "powershell", "odbc", "iscsi", "perfmon", "resmon", "eventvwr", "compmgmt",
            "taskschd", "charmap", "psr.exe", "mstsc",
        ];
        if GUID_NOISE.iter().any(|k| tgt.contains(k)) {
            return true;
        }
    }

    let sub = entry.path_lower.as_str();
    const NOISY_DIRS: &[&str] = &[
        "\\administrative tools\\",
        "\\windows administrative tools\\",
        "\\system tools\\",
        "\\windows system\\",
        "\\accessories\\",
        "\\windows accessories\\",
        "\\maintenance\\",
        "\\windows powershell\\",
        "\\accessibility\\",
        "\\ease of access\\",
        "\\installation manager\\",
        "\\java\\",
        "\\python ",
        "tools 20",
        "\\blackmagic raw\\",
        "\\windows kits\\",
    ];
    if NOISY_DIRS.iter().any(|d| sub.contains(d)) {
        return true;
    }

    const NOISY_WORDS: &[&str] = &[
        // Docs / web / support / updaters
        "uninstall", "readme", "help", "manual", "documentation", "module docs", "release notes",
        "faqs", "website", "support center", "about ", "check for updates", "configure ",
        "wizard", "installer", "install additional", "setup", "background downloader",
        "license manager", "template editor", "routing library", "speed test", " rx ",
        // System / admin / dev-CLI tools
        "administrative tools", "windows tools", "command prompt", "powershell",
        "developer command", "git cmd", "git gui", "idle (", "registry editor",
        "resource monitor", "network monitor", "component services", "computer management",
        "defragment", "recovery drive", "disk cleanup", "character map", "event viewer",
        "task scheduler", "odbc", "iscsi", "system information", "system configuration",
        "memory diagnostics", "windows memory", "windows defender", "print management",
        "remote desktop", "steps recorder", "performance analyzer", "performance recorder",
        "performance test", "gpuview", "driver console", "wsl settings",
        // Built-in accessibility / inbox helper applets
        "live captions", "narrator", "magnifier", "on-screen keyboard", "voice access",
        "speech recognition", "click to do", "get started", "tips", "feedback hub",
        "quick assist", "windows backup", "pc health check", "xbox game bar", "dev home",
        "windows security", "microsoft copilot",
    ];
    if NOISY_WORDS.iter().any(|w| nl.contains(w)) {
        return true;
    }

    matches!(
        nl,
        "dfrgui"
            | "recoverydrive"
            | "services"
            | "run"
            | "control panel"
            | "python 3.12"
            | "python 3.13"
            | "python 3.14"
            | "node.js"
    )
}

/// Returns `true` if `entry` can be launched elevated with `ShellExecuteW("runas")`.
pub fn can_run_as_admin(entry: &IndexEntry) -> bool {
    match entry.kind {
        EntryKind::App | EntryKind::File | EntryKind::Recent | EntryKind::Command => true,
        EntryKind::Action => {
            let t = entry.launch_target.trim().to_ascii_lowercase();
            !t.is_empty()
                && !t.starts_with("action:")
                && !t.starts_with("ms-settings:")
                && !t.starts_with("ms-screenclip:")
        }
        EntryKind::UwpApp => {
            let t = entry.launch_target.to_ascii_lowercase();
            t.contains("windowsterminal")
                || t.contains("powershell")
                || entry.name_lower.contains("terminal")
                || entry.name_lower.contains("powershell")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consumer_apps_stay_visible_and_secondary_apps_are_hidden() {
        let lnk = |name: &str, path: &str| IndexEntry::new(name, path, path, EntryKind::App);
        let uwp = |name: &str, target: &str| IndexEntry::new(name, "", target, EntryKind::UwpApp);

        // Consumer & Win-Lite suite apps -> visible
        for e in [
            lnk("Google Chrome", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Google Chrome.lnk"),
            lnk("Visual Studio Code", r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Visual Studio Code\Visual Studio Code.lnk"),
            lnk("Discord", r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Discord Inc\Discord.lnk"),
            lnk("Spotify", r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Spotify.lnk"),
            lnk("Rust Explorer", r"C:\WinLite\bin\rust-explorer.exe"),
            uwp("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            lnk("SOLIDWORKS 2025", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\SOLIDWORKS 2025\SOLIDWORKS 2025.lnk"),
            lnk("Steam", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Steam\Steam.lnk"),
        ] {
            assert!(!is_secondary_app(&e), "expected visible: {}", e.name);
        }

        // Raw .exe duplicates, help docs, admin/dev clutter -> hidden
        for e in [
            lnk("chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            uwp("7-Zip Help", r"{6D809377-6AF0-444B-8957-A3773F02200E}\7-Zip\7-zip.chm"),
            lnk("Registry Editor", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Administrative Tools\Registry Editor.lnk"),
            lnk("Git Release Notes", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Git\Git Release Notes.lnk"),
            lnk("Node.js website", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Node.js\Node.js website.lnk"),
            lnk("SOLIDWORKS Rx 2025", r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\SOLIDWORKS Tools 2025\SOLIDWORKS Rx 2025.lnk"),
            lnk("Administrative Tools", r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Administrative Tools.lnk"),
        ] {
            assert!(is_secondary_app(&e), "expected hidden: {}", e.name);
        }
    }

    #[test]
    fn can_run_as_admin_covers_apps_commands_actions_and_terminal_uwp() {
        let mk = |name: &str, target: &str, kind: EntryKind| IndexEntry::new(name, "", target, kind);

        assert!(can_run_as_admin(&mk("Notepad", r"C:\Windows\notepad.exe", EntryKind::App)));
        assert!(can_run_as_admin(&mk("script.ps1", r"C:\tmp\script.ps1", EntryKind::File)));
        assert!(can_run_as_admin(&mk("ipconfig", "cmdk:ipconfig", EntryKind::Command)));
        assert!(can_run_as_admin(&mk("Windows Terminal", "wt.exe", EntryKind::Action)));
        assert!(can_run_as_admin(&mk("Services", "services.msc", EntryKind::Action)));
        assert!(can_run_as_admin(&mk("Network Connections", "ncpa.cpl", EntryKind::Action)));
        assert!(can_run_as_admin(&mk("Command Prompt", "cmd.exe", EntryKind::Action)));
        assert!(can_run_as_admin(&mk("PowerShell", "powershell.exe", EntryKind::Action)));
        assert!(can_run_as_admin(&mk(
            "Terminal",
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            EntryKind::UwpApp
        )));
        assert!(can_run_as_admin(&mk(
            "PowerShell 7",
            "Microsoft.PowerShell_8wekyb3d8bbwe!App",
            EntryKind::UwpApp
        )));

        assert!(!can_run_as_admin(&mk("Display Settings", "ms-settings:display", EntryKind::Action)));
        assert!(!can_run_as_admin(&mk("Snipping Tool", "ms-screenclip:", EntryKind::Action)));
        assert!(!can_run_as_admin(&mk("Lock PC", "action:lock", EntryKind::Action)));
        assert!(!can_run_as_admin(&mk("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", EntryKind::UwpApp)));
        assert!(!can_run_as_admin(&mk("clip", "hello", EntryKind::Clipboard)));
        assert!(!can_run_as_admin(&mk("calc", "42", EntryKind::Calc)));
    }
}
