//! Windows-only process RAM inspection, HKCU startup entries, and sibling binary helpers.

use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use win_lite_core::guardian::{snapshot_processes, terminate_pid};
use win_lite_core::win_util::to_wide;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, SW_SHOWNORMAL, WM_CLOSE};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

#[derive(Debug, Clone)]
pub struct AppRamRow {
    pub name: &'static str,
    pub exe: &'static str,
    pub running: bool,
    pub pid_count: usize,
    pub ws_mb: f64,
    pub priv_mb: f64,
}

const SUITE_TARGETS: &[(&str, &str)] = &[
    ("QuickSearch", "quicksearch.exe"),
    ("Rust Explorer", "rust-explorer.exe"),
    ("Rust Taskbar", "rust-taskbar.exe"),
    ("Win-Lite Settings", "win-lite-settings.exe"),
];

pub fn query_suite_ram() -> Vec<AppRamRow> {
    let procs = snapshot_processes();
    SUITE_TARGETS
        .iter()
        .map(|&(name, exe)| {
            let mut pid_count = 0usize;
            let mut ws_mb = 0.0f64;
            let mut priv_mb = 0.0f64;
            for p in &procs {
                if p.exe_lower == exe {
                    pid_count += 1;
                    unsafe {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.pid) {
                            let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
                            pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb).is_ok() {
                                ws_mb += pmc.WorkingSetSize as f64 / (1024.0 * 1024.0);
                                priv_mb += pmc.PagefileUsage as f64 / (1024.0 * 1024.0);
                            }
                            let _ = CloseHandle(h);
                        }
                    }
                }
            }
            AppRamRow {
                name,
                exe,
                running: pid_count > 0,
                pid_count,
                ws_mb,
                priv_mb,
            }
        })
        .collect()
}

pub fn sibling_exe_path(exe_name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join(exe_name)))
}

pub fn shell_open(hwnd: HWND, target: &str, args: Option<&str>) {
    let verb_w = to_wide("open");
    let target_w = to_wide(target);
    let args_w = args.map(to_wide);
    let args_ptr = args_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            args_ptr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn launch_sibling_exe(hwnd: HWND, exe_name: &str, args: Option<&str>) {
    if let Some(path) = sibling_exe_path(exe_name) {
        if path.exists() {
            shell_open(hwnd, &path.to_string_lossy(), args);
        }
    }
}

pub fn restart_sibling_exe(hwnd: HWND, exe_name: &str) {
    let target_lower = exe_name.to_ascii_lowercase();
    for p in snapshot_processes() {
        if p.exe_lower == target_lower {
            let _ = terminate_pid(p.pid);
        }
    }
    let exe_owned = exe_name.to_string();
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        launch_sibling_exe(HWND(hwnd_raw as *mut _), &exe_owned, None);
    });
}

pub fn open_path(hwnd: HWND, path: &Path) {
    if path.exists() {
        shell_open(hwnd, &path.to_string_lossy(), None);
    }
}

pub fn clear_quicksearch_cache() -> bool {
    let path = quicksearch::config::Config::index_cache_path();
    if path.exists() {
        std::fs::remove_file(path).is_ok()
    } else {
        true
    }
}

pub fn quit_quicksearch() -> bool {
    let cls_w = to_wide("QuickSearchPopupClass");
    let mut signalled = false;
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                signalled = true;
            }
        }
    }
    if signalled {
        return true;
    }
    let mut killed = false;
    for p in snapshot_processes() {
        if p.exe_lower == "quicksearch.exe" {
            let _ = terminate_pid(p.pid);
            killed = true;
        }
    }
    killed
}

pub fn reset_explorer_quick_access() -> bool {
    if let Some(path) = rust_explorer::model::quick_access_file_path() {
        if path.exists() {
            return std::fs::remove_file(path).is_ok();
        }
    }
    true
}

pub fn is_run_entry_enabled(value_name: &str) -> bool {
    let subkey_w = to_wide(RUN_SUBKEY);
    let name_w = to_wide(value_name);
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            None,
            None,
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

pub fn set_run_entry(value_name: &str, exe_name: &str, enable: bool) -> Result<(), String> {
    let subkey_w = to_wide(RUN_SUBKEY);
    let name_w = to_wide(value_name);
    unsafe {
        let mut hkey = zeroed();
        let res = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if res.is_err() {
            return Err("Failed to open HKCU Run registry key".to_string());
        }
        if enable {
            let Some(path) = sibling_exe_path(exe_name) else {
                let _ = RegCloseKey(hkey);
                return Err(format!("Could not locate {exe_name}"));
            };
            let quoted = format!("\"{}\"", path.to_string_lossy());
            let val_w = to_wide(&quoted);
            let bytes = std::slice::from_raw_parts(
                val_w.as_ptr() as *const u8,
                val_w.len() * size_of::<u16>(),
            );
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            );
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
    Ok(())
}
