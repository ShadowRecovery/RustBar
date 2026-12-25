use crate::win_util::to_wide;
use rustbar_start::config::Config;
use rustbar_start::model::{EntryKind, IndexEntry};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
    SHGetKnownFolderItem, KNOWN_FOLDER_FLAG, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};

const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Self {
                should_uninit: true,
            }
        } else if hr == RPC_E_CHANGED_MODE {
            Self {
                should_uninit: false,
            }
        } else {
            Self {
                should_uninit: false,
            }
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Builds the full in-memory index of system actions, installed apps, recent items, and user files.
pub fn build_index(cfg: &Config) -> Vec<IndexEntry> {
    let mut entries = builtin_actions();
    entries.extend(scan_installed_apps());
    entries.extend(scan_recent_items(120));
    entries.extend(scan_user_files(cfg));
    entries
}

fn builtin_actions() -> Vec<IndexEntry> {
    let items = [
        ("Windows Settings", "Open system settings", "ms-settings:"),
        ("Display Settings", "Resolution, scaling & monitors", "ms-settings:display"),
        ("Sound Settings", "Audio devices & volume", "ms-settings:sound"),
        ("Wi-Fi Settings", "Wireless networks", "ms-settings:network-wifi"),
        ("Bluetooth & Devices", "Manage Bluetooth & peripherals", "ms-settings:bluetooth"),
        ("Storage Settings", "Disk space & cleanup", "ms-settings:storagesense"),
        ("Installed Apps", "Uninstall or manage apps", "ms-settings:appsfeatures"),
        ("Startup Apps", "Manage login startup items", "ms-settings:startupapps"),
        ("Windows Update", "Check for updates", "ms-settings:windowsupdate"),
        ("Power & Battery", "Sleep, screen & power modes", "ms-settings:powersleep"),
        ("Personalization", "Theme, colors & taskbar", "ms-settings:personalization"),
        ("Task Manager", "View processes & performance", "taskmgr.exe"),
        ("Control Panel", "Classic system control panel", "control.exe"),
        ("Device Manager", "Manage hardware & drivers", "devmgmt.msc"),
        ("Disk Management", "Partitions & volumes", "diskmgmt.msc"),
        ("Services", "Manage Windows background services", "services.msc"),
        ("Event Viewer", "Inspect Windows logs", "eventvwr.msc"),
        ("Resource Monitor", "CPU, RAM, disk & network live view", "resmon.exe"),
        ("Registry Editor", "Edit Windows registry", "regedit.exe"),
        ("Environment Variables", "Edit user & system PATH/env", "rundll32.exe sysdm.cpl,EditEnvironmentVariables"),
        ("Network Connections", "View network adapters", "ncpa.cpl"),
        ("Programs & Features", "Classic uninstall panel", "appwiz.cpl"),
        ("Command Prompt", "Open cmd.exe", "cmd.exe"),
        ("PowerShell", "Open Windows PowerShell", "powershell.exe"),
        ("Windows Terminal", "Open Windows Terminal", "wt.exe"),
        ("Snipping Tool", "Take screenshot", "ms-screenclip:"),
        ("This PC", "Open File Explorer at This PC", "action:open-this-pc"),
        ("Lock PC", "Lock Windows session immediately", "action:lock"),
        ("Sleep PC", "Put Windows to sleep", "action:sleep"),
        ("Restart Explorer", "Restart Windows Explorer shell", "action:restart-explorer"),
        ("RustBar Start Config", "Open RustBar Start config folder", "action:open-config"),
    ];

    items
        .into_iter()
        .map(|(name, sub, target)| IndexEntry::new(name, sub, target, EntryKind::Action))
        .collect()
}

fn scan_installed_apps() -> Vec<IndexEntry> {
    let mut by_key: HashMap<String, IndexEntry> = HashMap::new();

    if let Some(full) = Config::default().resolved_file_explorer() {
        by_key.insert(
            "rust explorer".to_string(),
            IndexEntry::new("Rust Explorer", full.clone(), full, EntryKind::App),
        );
    }

    for root in start_menu_roots() {
        collect_shortcuts_recursive(&root, &mut by_key);
    }

    for item in scan_app_paths_registry() {
        let key = normalize_key(&item.name);
        by_key.entry(key).or_insert(item);
    }

    for item in scan_uwp_apps_folder() {
        let key = normalize_key(&item.name);
        by_key.entry(key).or_insert(item);
    }

    let mut out: Vec<IndexEntry> = by_key.into_values().collect();
    out.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    out
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        let p = PathBuf::from(program_data).join("Microsoft\\Windows\\Start Menu\\Programs");
        if p.is_dir() {
            roots.push(p);
        }
    }
    if let Ok(app_data) = std::env::var("APPDATA") {
        let p = PathBuf::from(app_data).join("Microsoft\\Windows\\Start Menu\\Programs");
        if p.is_dir() {
            roots.push(p);
        }
    }
    roots
}

fn collect_shortcuts_recursive(dir: &Path, by_key: &mut HashMap<String, IndexEntry>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_shortcuts_recursive(&path, by_key);
            continue;
        }

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "lnk" | "url" | "appref-ms") {
            continue;
        }

        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = stem.to_ascii_lowercase();
        if lower.contains("uninstall") || lower.starts_with("readme") || lower.contains("help") {
            continue;
        }

        let full = path.to_string_lossy().to_string();
        let key = normalize_key(stem);
        by_key
            .entry(key)
            .or_insert_with(|| IndexEntry::new(stem.to_string(), full.clone(), full, EntryKind::App));
    }
}

/// Enumerates executables registered under `App Paths` in HKLM and HKCU.
fn scan_app_paths_registry() -> Vec<IndexEntry> {
    let mut out = Vec::new();
    let subkey = to_wide("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths");

    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        unsafe {
            let mut root_key: HKEY = zeroed();
            if RegOpenKeyExW(hive, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut root_key).is_err() {
                continue;
            }

            let mut idx = 0u32;
            let mut name_buf = [0u16; 260];
            loop {
                let mut name_len = name_buf.len() as u32;
                let err = RegEnumKeyExW(
                    root_key,
                    idx,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                if err.is_err() {
                    break;
                }
                idx += 1;

                let key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                if let Some(target) = read_default_reg_string(root_key, &key_name) {
                    let clean_target = target.trim().trim_matches('"').to_string();
                    if !clean_target.is_empty() && Path::new(&clean_target).exists() {
                        let display = key_name
                            .strip_suffix(".exe")
                            .or_else(|| key_name.strip_suffix(".EXE"))
                            .unwrap_or(&key_name)
                            .to_string();
                        out.push(IndexEntry::new(
                            display,
                            clean_target.clone(),
                            clean_target,
                            EntryKind::App,
                        ));
                    }
                }
            }
            let _ = RegCloseKey(root_key);
        }
    }
    out
}

unsafe fn read_default_reg_string(parent: HKEY, subkey_name: &str) -> Option<String> {
    let sub_w = to_wide(subkey_name);
    let mut sub_hkey: HKEY = zeroed();
    if RegOpenKeyExW(parent, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut sub_hkey).is_err() {
        return None;
    }

    let mut reg_type = REG_VALUE_TYPE(0);
    let mut bytes_len = 0u32;
    let mut result = None;

    if RegQueryValueExW(
        sub_hkey,
        PCWSTR::null(),
        None,
        Some(&mut reg_type),
        None,
        Some(&mut bytes_len),
    )
    .is_ok()
        && bytes_len > 2
        && bytes_len <= 2048
        && reg_type == REG_SZ
    {
        let mut buf = vec![0u8; bytes_len as usize];
        if RegQueryValueExW(
            sub_hkey,
            PCWSTR::null(),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut bytes_len),
        )
        .is_ok()
        {
            let u16_slice = std::slice::from_raw_parts(
                buf.as_ptr() as *const u16,
                (bytes_len as usize) / 2,
            );
            let s = String::from_utf16_lossy(u16_slice)
                .trim_end_matches('\0')
                .to_string();
            if !s.is_empty() {
                result = Some(s);
            }
        }
    }

    let _ = RegCloseKey(sub_hkey);
    result
}

fn scan_recent_items(limit: usize) -> Vec<IndexEntry> {
    let Ok(app_data) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let recent_dir = PathBuf::from(app_data).join("Microsoft\\Windows\\Recent");
    let Ok(read_dir) = fs::read_dir(&recent_dir) else {
        return Vec::new();
    };

    let mut items: Vec<(std::time::SystemTime, String, String)> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "lnk" {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        items.push((
            modified,
            stem.to_string(),
            path.to_string_lossy().to_string(),
        ));
    }

    items.sort_by(|a, b| b.0.cmp(&a.0));
    let now = std::time::SystemTime::now();
    items
        .into_iter()
        .take(limit)
        .map(|(modified, name, full)| {
            let rel = format_relative_time(now, modified);
            IndexEntry::new(name, rel, full, EntryKind::Recent)
        })
        .collect()
}

fn format_relative_time(now: std::time::SystemTime, then: std::time::SystemTime) -> String {
    let Ok(elapsed) = now.duration_since(then) else {
        return "Recently opened".to_string();
    };
    let secs = elapsed.as_secs();
    if secs < 120 {
        "Just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 172_800 {
        "Yesterday".to_string()
    } else {
        format!("{}d ago", secs / 86400)
    }
}

fn scan_uwp_apps_folder() -> Vec<IndexEntry> {
    let _com = ComGuard::init_sta();
    let mut out = Vec::new();

    unsafe {
        let Ok(apps_folder): Result<IShellItem, _> =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KNOWN_FOLDER_FLAG(0), None)
        else {
            return out;
        };

        let Ok(enumerator): Result<IEnumShellItems, _> =
            apps_folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return out;
        };

        let mut arr: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;

        while enumerator.Next(&mut arr, Some(&mut fetched)).is_ok() && fetched > 0 {
            if let Some(item) = arr[0].take() {
                if let Some(entry) = shell_item_to_entry(&item) {
                    out.push(entry);
                }
            }
            fetched = 0;
        }
    }

    out
}

unsafe fn shell_item_to_entry(item: &IShellItem) -> Option<IndexEntry> {
    let display = pwstr_to_string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?;
    let trimmed = display.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(item2) = item.cast::<IShellItem2>() {
        if let Ok(aumid_ptr) = item2.GetString(&PKEY_APPUSERMODEL_ID) {
            if let Some(aumid) = pwstr_to_string(aumid_ptr) {
                if !aumid.is_empty() {
                    return Some(IndexEntry::new(
                        trimmed.to_string(),
                        format!("Windows App ({aumid})"),
                        aumid,
                        EntryKind::UwpApp,
                    ));
                }
            }
        }
    }

    if let Ok(parsing_ptr) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
        if let Some(target) = pwstr_to_string(parsing_ptr) {
            if !target.is_empty() {
                return Some(IndexEntry::new(
                    trimmed.to_string(),
                    target.clone(),
                    target,
                    EntryKind::App,
                ));
            }
        }
    }

    None
}

unsafe fn pwstr_to_string(ptr: PWSTR) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = ptr.to_string().ok();
    CoTaskMemFree(Some(ptr.0 as *const _));
    s
}

fn scan_user_files(cfg: &Config) -> Vec<IndexEntry> {
    let roots = cfg.resolved_roots();
    if cfg.use_usn_journal {
        if let Some(usn_entries) =
            rustbar_start::cache::win::try_enumerate_usn_roots(&roots, &cfg.ignore_dirs, cfg.max_files)
        {
            return usn_entries;
        }
    }

    let ignore: HashSet<String> = cfg
        .ignore_dirs
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let max_files = cfg.max_files;
    let max_depth = cfg.max_depth;

    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots.into_iter().map(|p| (p, 0usize)).collect();

    while let Some((dir, depth)) = stack.pop() {
        if out.len() >= max_files {
            break;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };

        for entry in read_dir.flatten() {
            if out.len() >= max_files {
                break;
            }
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            if name.starts_with('.')
                || name.eq_ignore_ascii_case("desktop.ini")
                || name.eq_ignore_ascii_case("thumbs.db")
            {
                continue;
            }

            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }

            let path = entry.path();
            let full = path.to_string_lossy().to_string();

            if ft.is_dir() {
                if ignore.contains(&name.to_ascii_lowercase()) {
                    continue;
                }
                out.push(IndexEntry::new(
                    name.to_string(),
                    full.clone(),
                    full,
                    EntryKind::Dir,
                ));
                if depth + 1 < max_depth {
                    stack.push((path, depth + 1));
                }
            } else if ft.is_file() {
                out.push(IndexEntry::new(
                    name.to_string(),
                    full.clone(),
                    full,
                    EntryKind::File,
                ));
            }
        }
    }

    out
}

fn normalize_key(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}
