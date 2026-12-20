//! Native Windows HKCU-only installer and uninstaller engine for Win-Lite.

use crate::bundle::{unpack_bundle, BundledFile, SUITE_BINARIES};
use crate::plan::InstallOptions;
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use win_lite_core::guardian::{snapshot_processes, terminate_pid};
use win_lite_core::win_util::to_wide;
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_Startup, IShellLinkW, SHChangeNotify,
    SHGetKnownFolderPath, ShellExecuteW, ShellLink, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED,
    SHCNF_IDLIST,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const SEARCH_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const ADV_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const EXPLORER_POLICY_SUBKEY: &str = r"Software\Policies\Microsoft\Windows\Explorer";
const DIR_QS_SUBKEY: &str = r"Software\Classes\Directory\shell\QuickSearch";
const BG_QS_SUBKEY: &str = r"Software\Classes\Directory\Background\shell\QuickSearch";
const FOLDER_OPEN_SUBKEY: &str = r"Software\Classes\Folder\shell\open";
const DIR_OPEN_SUBKEY: &str = r"Software\Classes\Directory\shell\open";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WinLite";

const USER_CONFIG_FILES: &[&str] = &[
    "theme.json",
    "custom_theme.json",
    "window_state.json",
    "quick_access.json",
    "quicksearch.toml",
    "taskbar.toml",
];

#[derive(Debug, Clone)]
pub struct InstallSummary {
    pub bin_dir: PathBuf,
    pub total_bytes: usize,
    pub files_written: usize,
}

#[cfg(has_embedded_payload)]
pub fn embedded_payload() -> Option<&'static [u8]> {
    Some(include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin")))
}

#[cfg(not(has_embedded_payload))]
pub fn embedded_payload() -> Option<&'static [u8]> {
    None
}

/// Validates the embedded `WLBN` payload in memory without modifying disk or registry.
pub fn verify_embedded_bundle() -> Result<Vec<(String, usize, u32)>, String> {
    let blob = embedded_payload()
        .ok_or_else(|| "no embedded payload compiled into this binary".to_string())?;
    let files = unpack_bundle(blob)?;
    for &required in SUITE_BINARIES {
        let found = files.iter().find(|f| f.name == required);
        match found {
            Some(f) if !f.data.is_empty() => {}
            Some(_) => return Err(format!("embedded binary is empty: {required}")),
            None => return Err(format!("missing required embedded binary: {required}")),
        }
    }
    Ok(files
        .into_iter()
        .map(|f| (f.name, f.data.len(), f.crc32))
        .collect())
}

fn load_payload_files() -> Result<Vec<BundledFile>, String> {
    if let Some(blob) = embedded_payload() {
        let files = unpack_bundle(blob)?;
        for &required in SUITE_BINARIES {
            if !files.iter().any(|f| f.name == required && !f.data.is_empty()) {
                return Err(format!("embedded payload is missing {required}"));
            }
        }
        return Ok(files);
    }

    // Dev fallback: read sibling `bin\` next to the setup executable.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .ok_or_else(|| "could not resolve setup executable directory".to_string())?;
    let mut candidates = vec![exe_dir.clone(), exe_dir.join("bin")];
    if let Some(parent) = exe_dir.parent() {
        candidates.push(parent.join("bin"));
    }
    let bin_dir = candidates
        .into_iter()
        .find(|d| SUITE_BINARIES.iter().all(|name| d.join(name).is_file()))
        .ok_or_else(|| {
            "no embedded payload found and sibling bin/ folder is missing suite binaries"
                .to_string()
        })?;

    let mut files = Vec::with_capacity(SUITE_BINARIES.len());
    for &name in SUITE_BINARIES {
        let p = bin_dir.join(name);
        let data = fs::read(&p).map_err(|e| format!("failed reading {}: {e}", p.display()))?;
        let crc32 = crc32fast::hash(&data);
        files.push(BundledFile {
            name: name.to_string(),
            data,
            crc32,
        });
    }
    Ok(files)
}

fn stop_winlite_processes() {
    for p in snapshot_processes() {
        if SUITE_BINARIES
            .iter()
            .any(|&b| b.eq_ignore_ascii_case(&p.exe_lower))
        {
            let _ = terminate_pid(p.pid);
        }
    }
    std::thread::sleep(Duration::from_millis(450));
}

fn reg_set_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let data_w = to_wide(data);
    unsafe {
        let mut hkey = zeroed();
        let st = RegCreateKeyExW(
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
        if st.is_err() {
            return Err(format!("RegCreateKeyExW failed for HKCU\\{subkey}: {st:?}"));
        }
        let name_ptr = name_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let bytes =
            std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * size_of::<u16>());
        let set_st = RegSetValueExW(hkey, name_ptr, 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        if set_st.is_err() {
            return Err(format!("RegSetValueExW failed for HKCU\\{subkey}: {set_st:?}"));
        }
    }
    Ok(())
}

fn reg_set_dword(subkey: &str, value_name: &str, value: u32) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(value_name);
    let bytes = value.to_le_bytes();
    unsafe {
        let mut hkey = zeroed();
        let st = RegCreateKeyExW(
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
        if st.is_err() {
            return Err(format!("RegCreateKeyExW failed for HKCU\\{subkey}: {st:?}"));
        }
        let set_st = RegSetValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        );
        let _ = RegCloseKey(hkey);
        if set_st.is_err() {
            return Err(format!(
                "RegSetValueExW DWORD failed for HKCU\\{subkey}\\{value_name}: {set_st:?}"
            ));
        }
    }
    Ok(())
}

fn reg_delete_value(subkey: &str, value_name: &str) {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(value_name);
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_delete_tree(subkey: &str) {
    let subkey_w = to_wide(subkey);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()));
    }
}

fn backup_hkcu_key(subkey: &str, dest_file: &Path) {
    if dest_file.exists() {
        return;
    }
    let full = format!(r"HKCU\{subkey}");
    let _ = Command::new("reg.exe")
        .args(["export", &full, &dest_file.to_string_lossy(), "/y"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn restore_hkcu_backup(src_file: &Path) {
    if !src_file.exists() {
        return;
    }
    let _ = Command::new("reg.exe")
        .args(["import", &src_file.to_string_lossy()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn known_folder_path(folder_id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw: PWSTR = SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None).ok()?;
        let s = raw.to_string().ok();
        CoTaskMemFree(Some(raw.as_ptr() as *const _));
        s.map(PathBuf::from)
    }
}

fn create_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    args: Option<&str>,
    work_dir: &Path,
    desc: &str,
    icon_path: &Path,
) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating shortcut dir {}: {e}", parent.display()))?;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(ShellLink) failed: {e}"))?;
            let target_w = to_wide(&target_exe.to_string_lossy());
            link.SetPath(PCWSTR(target_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetPath failed: {e}"))?;
            if let Some(a) = args {
                let args_w = to_wide(a);
                link.SetArguments(PCWSTR(args_w.as_ptr()))
                    .map_err(|e| format!("IShellLinkW::SetArguments failed: {e}"))?;
            }
            let dir_w = to_wide(&work_dir.to_string_lossy());
            link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetWorkingDirectory failed: {e}"))?;
            let desc_w = to_wide(desc);
            link.SetDescription(PCWSTR(desc_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetDescription failed: {e}"))?;
            let icon_w = to_wide(&icon_path.to_string_lossy());
            link.SetIconLocation(PCWSTR(icon_w.as_ptr()), 0)
                .map_err(|e| format!("IShellLinkW::SetIconLocation failed: {e}"))?;
            let pf: IPersistFile = link
                .cast()
                .map_err(|e| format!("cast(IPersistFile) failed: {e}"))?;
            let lnk_w = to_wide(&lnk_path.to_string_lossy());
            pf.Save(PCWSTR(lnk_w.as_ptr()), true)
                .map_err(|e| format!("IPersistFile::Save failed for {}: {e}", lnk_path.display()))?;
            Ok(())
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

fn notify_shell_assoc_changed() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

pub fn shell_launch(exe: &Path, args: Option<&str>) {
    if !exe.is_file() {
        return;
    }
    let verb_w = to_wide("open");
    let exe_w = to_wide(&exe.to_string_lossy());
    let args_w = args.map(to_wide);
    let args_ptr = args_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let work_w = exe
        .parent()
        .map(|d| to_wide(&d.to_string_lossy()))
        .unwrap_or_else(|| to_wide(""));
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(exe_w.as_ptr()),
            args_ptr,
            PCWSTR(work_w.as_ptr()),
            SW_SHOWNORMAL,
        );
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("exe.tmp");
    if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp);
    fs::write(path, bytes).map_err(|e| format!("failed writing {}: {e}", path.display()))
}

pub fn run_install(
    opts: &InstallOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<InstallSummary, String> {
    on_progress(0.05, "Verifying bundled Win-Lite binaries...");
    let files = load_payload_files()?;

    on_progress(0.15, "Stopping any running Win-Lite processes...");
    stop_winlite_processes();

    on_progress(0.25, "Preparing install folder & HKCU backups...");
    let bin_dir = opts.install_dir.join("bin");
    let backup_dir = opts.install_dir.join("backup");
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("failed creating {}: {e}", bin_dir.display()))?;
    fs::create_dir_all(&backup_dir)
        .map_err(|e| format!("failed creating {}: {e}", backup_dir.display()))?;
    backup_hkcu_key(SEARCH_SUBKEY, &backup_dir.join("hkcu_search.reg"));
    backup_hkcu_key(r"Software\Classes\Folder", &backup_dir.join("hkcu_folder.reg"));
    backup_hkcu_key(
        r"Software\Classes\Directory",
        &backup_dir.join("hkcu_directory.reg"),
    );

    on_progress(0.45, "Extracting Win-Lite executables...");
    let mut total_bytes = 0usize;
    for f in &files {
        let dest = bin_dir.join(&f.name);
        write_atomic(&dest, &f.data)?;
        total_bytes += f.data.len();
    }

    on_progress(0.60, "Installing uninstaller...");
    let uninstaller_path = opts.install_dir.join("WinLite-Uninstall.exe");
    if let Ok(cur_exe) = std::env::current_exe() {
        let same = fs::canonicalize(&cur_exe)
            .ok()
            .zip(fs::canonicalize(&uninstaller_path).ok())
            .map(|(a, b)| a == b)
            .unwrap_or(false);
        if !same {
            let _ = fs::copy(&cur_exe, &uninstaller_path);
        }
    }

    on_progress(0.72, "Applying HKCU shell integration...");
    let qs_exe = bin_dir.join("quicksearch.exe");
    let re_exe = bin_dir.join("rust-explorer.exe");
    let tb_exe = bin_dir.join("rust-taskbar.exe");
    let st_exe = bin_dir.join("win-lite-settings.exe");

    if opts.install_quicksearch {
        let qs_str = qs_exe.to_string_lossy();
        for key in [DIR_QS_SUBKEY, BG_QS_SUBKEY] {
            let cmd_key = format!(r"{key}\command");
            reg_set_sz(key, None, "Search with QuickSearch")?;
            reg_set_sz(key, Some("Icon"), &format!("\"{qs_str}\",0"))?;
            reg_set_sz(&cmd_key, None, &format!("\"{qs_str}\" --dir \"%V\""))?;
        }
        let _ = reg_set_dword(SEARCH_SUBKEY, "BingSearchEnabled", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "CortanaConsent", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "IsDynamicSearchBoxEnabled", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "SearchboxTaskbarMode", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "SearchboxTaskbarModeCache", 0);
        let _ = reg_set_dword(ADV_SUBKEY, "TaskbarDa", 0);
        let _ = reg_set_dword(EXPLORER_POLICY_SUBKEY, "DisableSearchBoxSuggestions", 1);
        if opts.start_with_windows {
            reg_set_sz(RUN_SUBKEY, Some("QuickSearch"), &format!("\"{qs_str}\""))?;
        } else {
            reg_delete_value(RUN_SUBKEY, "QuickSearch");
        }
    } else {
        reg_delete_value(RUN_SUBKEY, "QuickSearch");
        reg_delete_tree(DIR_QS_SUBKEY);
        reg_delete_tree(BG_QS_SUBKEY);
    }

    if opts.install_explorer {
        let re_str = re_exe.to_string_lossy();
        for key in [
            format!(r"{FOLDER_OPEN_SUBKEY}\command"),
            format!(r"{DIR_OPEN_SUBKEY}\command"),
        ] {
            reg_set_sz(&key, None, &format!("\"{re_str}\" \"%1\""))?;
            reg_set_sz(&key, Some("DelegateExecute"), "")?;
        }
    }

    if opts.install_taskbar && opts.start_with_windows {
        let tb_str = tb_exe.to_string_lossy();
        reg_set_sz(RUN_SUBKEY, Some("RustTaskbar"), &format!("\"{tb_str}\""))?;
    } else {
        reg_delete_value(RUN_SUBKEY, "RustTaskbar");
    }

    on_progress(0.84, "Creating Start Menu & shortcuts...");
    if let Some(programs) = known_folder_path(&FOLDERID_Programs) {
        let sm_dir = programs.join("Win-Lite");
        let _ = fs::create_dir_all(&sm_dir);
        if opts.install_quicksearch {
            let _ = create_shortcut(
                &sm_dir.join("QuickSearch.lnk"),
                &qs_exe,
                None,
                &bin_dir,
                "QuickSearch & Rust Start Menu",
                &qs_exe,
            );
        }
        if opts.install_explorer {
            let _ = create_shortcut(
                &sm_dir.join("Rust Explorer.lnk"),
                &re_exe,
                None,
                &bin_dir,
                "Rust Explorer - Lightweight File Explorer",
                &re_exe,
            );
        }
        if opts.install_taskbar {
            let _ = create_shortcut(
                &sm_dir.join("Rust Taskbar.lnk"),
                &tb_exe,
                None,
                &bin_dir,
                "Rust Taskbar - Lightweight Windows 11 Taskbar",
                &tb_exe,
            );
        }
        let _ = create_shortcut(
            &sm_dir.join("Win-Lite Settings.lnk"),
            &st_exe,
            None,
            &bin_dir,
            "Win-Lite Suite Settings & Theme Creator",
            &st_exe,
        );
        if uninstaller_path.is_file() {
            let _ = create_shortcut(
                &sm_dir.join("Uninstall Win-Lite.lnk"),
                &uninstaller_path,
                Some("--uninstall"),
                &opts.install_dir,
                "Uninstall Win-Lite and restore Windows defaults",
                &uninstaller_path,
            );
        }
    }

    if let Some(startup) = known_folder_path(&FOLDERID_Startup) {
        if opts.install_quicksearch && opts.start_with_windows {
            let _ = create_shortcut(
                &startup.join("QuickSearch.lnk"),
                &qs_exe,
                None,
                &bin_dir,
                "QuickSearch & Rust Start Menu",
                &qs_exe,
            );
        } else {
            let _ = fs::remove_file(startup.join("QuickSearch.lnk"));
        }
        if opts.install_taskbar && opts.start_with_windows {
            let _ = create_shortcut(
                &startup.join("Rust Taskbar.lnk"),
                &tb_exe,
                None,
                &bin_dir,
                "Rust Taskbar - Lightweight Windows 11 Taskbar",
                &tb_exe,
            );
        } else {
            let _ = fs::remove_file(startup.join("Rust Taskbar.lnk"));
        }
    }

    if opts.create_desktop_shortcut {
        if let Some(desktop) = known_folder_path(&FOLDERID_Desktop) {
            if opts.install_explorer {
                let _ = create_shortcut(
                    &desktop.join("Rust Explorer.lnk"),
                    &re_exe,
                    None,
                    &bin_dir,
                    "Rust Explorer - Lightweight File Explorer",
                    &re_exe,
                );
            }
            let _ = create_shortcut(
                &desktop.join("Win-Lite Settings.lnk"),
                &st_exe,
                None,
                &bin_dir,
                "Win-Lite Suite Settings & Theme Creator",
                &st_exe,
            );
        }
    }

    notify_shell_assoc_changed();

    on_progress(0.92, "Registering in Installed Apps...");
    let version = env!("CARGO_PKG_VERSION");
    let uninst_str = uninstaller_path.to_string_lossy();
    let est_kb = (total_bytes / 1024).max(1) as u32;
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayName"), "Win-Lite")?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayVersion"), version)?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("Publisher"), "Win-Lite")?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("InstallLocation"),
        &opts.install_dir.to_string_lossy(),
    )?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("DisplayIcon"),
        &format!("\"{}\",0", st_exe.to_string_lossy()),
    )?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("UninstallString"),
        &format!("\"{uninst_str}\" --uninstall"),
    )?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("QuietUninstallString"),
        &format!("\"{uninst_str}\" --uninstall --silent"),
    )?;
    let _ = reg_set_dword(UNINSTALL_SUBKEY, "NoModify", 1);
    let _ = reg_set_dword(UNINSTALL_SUBKEY, "NoRepair", 1);
    let _ = reg_set_dword(UNINSTALL_SUBKEY, "EstimatedSize", est_kb);

    if opts.launch_after_install {
        on_progress(0.97, "Launching Win-Lite suite...");
        if opts.install_quicksearch {
            shell_launch(&qs_exe, None);
        }
        if opts.install_taskbar {
            shell_launch(&tb_exe, None);
        }
        shell_launch(&st_exe, None);
    }

    on_progress(1.0, "Win-Lite installed cleanly!");
    Ok(InstallSummary {
        bin_dir,
        total_bytes,
        files_written: files.len(),
    })
}

/// Uninstalls Win-Lite and restores HKCU Windows defaults. Returns `true` if the running
/// executable resides inside `opts.install_dir` and should be self-deleted on exit.
pub fn run_uninstall(
    opts: &InstallOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<bool, String> {
    let bin_dir = opts.install_dir.join("bin");
    let backup_dir = opts.install_dir.join("backup");

    on_progress(0.10, "Stopping Win-Lite processes...");
    stop_winlite_processes();

    on_progress(0.25, "Restoring native Windows taskbar...");
    let tb_exe = bin_dir.join("rust-taskbar.exe");
    if tb_exe.is_file() {
        if let Ok(mut child) = Command::new(&tb_exe)
            .arg("--restore-native")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = child.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            let _ = child.kill();
        }
    }

    on_progress(0.45, "Restoring HKCU Explorer & Search defaults...");
    reg_delete_value(RUN_SUBKEY, "QuickSearch");
    reg_delete_value(RUN_SUBKEY, "RustTaskbar");
    reg_delete_tree(DIR_QS_SUBKEY);
    reg_delete_tree(BG_QS_SUBKEY);
    reg_delete_tree(FOLDER_OPEN_SUBKEY);
    reg_delete_tree(DIR_OPEN_SUBKEY);
    reg_delete_value(EXPLORER_POLICY_SUBKEY, "DisableSearchBoxSuggestions");
    reg_delete_value(SEARCH_SUBKEY, "IsDynamicSearchBoxEnabled");
    reg_delete_value(SEARCH_SUBKEY, "SearchboxTaskbarMode");
    reg_delete_value(SEARCH_SUBKEY, "SearchboxTaskbarModeCache");

    restore_hkcu_backup(&backup_dir.join("hkcu_search.reg"));
    restore_hkcu_backup(&backup_dir.join("hkcu_folder.reg"));
    restore_hkcu_backup(&backup_dir.join("hkcu_directory.reg"));
    notify_shell_assoc_changed();

    on_progress(0.65, "Removing Start Menu & Desktop shortcuts...");
    if let Some(programs) = known_folder_path(&FOLDERID_Programs) {
        let _ = fs::remove_dir_all(programs.join("Win-Lite"));
        for lnk in ["QuickSearch.lnk", "Rust Explorer.lnk", "Rust Taskbar.lnk"] {
            let _ = fs::remove_file(programs.join(lnk));
        }
    }
    if let Some(startup) = known_folder_path(&FOLDERID_Startup) {
        for lnk in ["QuickSearch.lnk", "Rust Taskbar.lnk"] {
            let _ = fs::remove_file(startup.join(lnk));
        }
    }
    if let Some(desktop) = known_folder_path(&FOLDERID_Desktop) {
        for lnk in ["Rust Explorer.lnk", "Win-Lite Settings.lnk"] {
            let _ = fs::remove_file(desktop.join(lnk));
        }
    }

    on_progress(0.80, "Removing Installed Apps registration...");
    reg_delete_tree(UNINSTALL_SUBKEY);

    on_progress(0.92, "Removing installed binaries...");
    if bin_dir.exists() {
        let _ = fs::remove_dir_all(&bin_dir);
    }
    if opts.remove_user_data {
        for fname in USER_CONFIG_FILES {
            let _ = fs::remove_file(opts.install_dir.join(fname));
        }
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
    }

    let needs_self_delete = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            let exe_c = fs::canonicalize(exe).ok()?;
            let dir_c = fs::canonicalize(&opts.install_dir).ok()?;
            Some(exe_c.starts_with(dir_c))
        })
        .unwrap_or(false);

    on_progress(1.0, "Win-Lite removed and Windows defaults restored.");
    Ok(needs_self_delete)
}

/// Schedules deferred deletion of the running uninstaller binary and empty install directory.
pub fn schedule_self_delete(install_dir: &Path) {
    let Ok(self_exe) = std::env::current_exe() else {
        return;
    };
    let cmd = format!(
        "ping 127.0.0.1 -n 2 >nul & del /F /Q \"{}\" & rmdir /Q \"{}\"",
        self_exe.to_string_lossy(),
        install_dir.to_string_lossy()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}
