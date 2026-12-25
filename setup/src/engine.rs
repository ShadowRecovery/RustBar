//! Per-user install and uninstall. Everything goes in the install folder and `HKCU`, so no
//! administrator rights are needed and uninstalling leaves nothing behind.

use crate::bundle::{unpack_bundle, BundledFile, PROGRAMS};
use crate::plan::InstallOptions;
use rustbar_core::guardian::{snapshot_processes, terminate_pid};
use rustbar_core::win_util::to_wide;
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellExecuteW, ShellLink,
    KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "RustBar";
const RUN_START: &str = "RustBar Start";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustBar";
/// Where the taskbar keeps what it needs to undo its changes to Windows.
const APP_SUBKEY: &str = r"Software\RustBar";
const TASK_NAME: &str = "RustBar keep running";
const UNINSTALLER: &str = "RustBar-Uninstall.exe";

const SETTINGS_FILES: &[&str] = &[
    "config.toml",
    "pinned.json",
    "tray_prefs.json",
    "radio_favorites.json",
    "theme.json",
    "custom_theme.json",
    "language.json",
    "last_panic.log",
];

#[derive(Debug, Clone)]
pub struct InstallSummary {
    pub bin_dir: PathBuf,
}

#[cfg(has_embedded_payload)]
pub fn embedded_payload() -> Option<&'static [u8]> {
    Some(include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin")))
}

#[cfg(not(has_embedded_payload))]
pub fn embedded_payload() -> Option<&'static [u8]> {
    None
}

pub fn verify_embedded_bundle() -> Result<Vec<BundledFile>, String> {
    let blob = embedded_payload().ok_or_else(|| {
        "this installer was built without the programs: build them first".to_string()
    })?;
    let mut files = unpack_bundle(blob)?;
    files.retain(|f| PROGRAMS.contains(&f.name.as_str()) && !f.data.is_empty());
    files.sort_by_key(|f| PROGRAMS.iter().position(|p| *p == f.name));
    if files.len() == PROGRAMS.len() {
        Ok(files)
    } else {
        Err("the installer does not contain both programs".to_string())
    }
}

fn stop_running_programs() {
    let deadline = Instant::now() + Duration::from_millis(2500);
    loop {
        let mut found = false;
        for p in snapshot_processes() {
            if PROGRAMS.iter().any(|name| name.eq_ignore_ascii_case(&p.exe_lower)) {
                found = true;
                let _ = terminate_pid(p.pid);
            }
        }
        if !found || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let status = Command::new("schtasks.exe")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("could not run schtasks: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("schtasks failed with {status}"))
    }
}

/// A task that runs `rustbar.exe --keep-running` every minute, on battery too.
fn task_xml(exe: &Path) -> String {
    let command = exe
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Restarts RustBar if it crashes</Description>
  </RegistrationInfo>
  <Triggers>
    <TimeTrigger>
      <Repetition>
        <Interval>PT1M</Interval>
      </Repetition>
      <StartBoundary>2020-01-01T00:00:00</StartBoundary>
      <Enabled>true</Enabled>
    </TimeTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT1M</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>--keep-running</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn set_keep_running(exe: &Path, on: bool) -> Result<(), String> {
    if !on {
        // There may be no task to remove.
        let _ = schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]);
        return Ok(());
    }
    let xml = std::env::temp_dir().join(format!("rustbar-task-{}.xml", std::process::id()));
    let bytes: Vec<u8> = std::iter::once(0xFEFF)
        .chain(task_xml(exe).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    fs::write(&xml, bytes).map_err(|e| format!("failed writing {}: {e}", xml.display()))?;
    let result = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &xml.to_string_lossy(), "/F"]);
    let _ = fs::remove_file(&xml);
    result
}

fn start_menu_folder() -> Option<PathBuf> {
    known_folder_path(&FOLDERID_Programs).map(|programs| programs.join("RustBar"))
}

pub fn run_install(
    opts: &InstallOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<InstallSummary, String> {
    on_progress(0.10, "Checking the program...");
    let programs = verify_embedded_bundle()?;

    on_progress(0.25, "Closing a running RustBar...");
    stop_running_programs();

    on_progress(0.45, "Copying files...");
    let bin_dir = opts.install_dir.join("bin");
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("failed creating {}: {e}", bin_dir.display()))?;
    for program in &programs {
        write_atomic(&bin_dir.join(&program.name), &program.data)?;
    }
    let exe = bin_dir.join(PROGRAMS[0]);
    let start = bin_dir.join(PROGRAMS[1]);

    let uninstaller = opts.install_dir.join(UNINSTALLER);
    let current = std::env::current_exe().map_err(|e| format!("cannot find setup: {e}"))?;
    if fs::canonicalize(&current).ok() != fs::canonicalize(&uninstaller).ok() {
        fs::copy(&current, &uninstaller)
            .map_err(|e| format!("failed writing {}: {e}", uninstaller.display()))?;
    }

    on_progress(0.65, "Setting up startup...");
    if opts.start_with_windows {
        reg_set_sz(RUN_SUBKEY, Some(RUN_VALUE), &format!("\"{}\"", exe.display()))?;
        reg_set_sz(RUN_SUBKEY, Some(RUN_START), &format!("\"{}\"", start.display()))?;
    } else {
        reg_delete_value(RUN_SUBKEY, RUN_VALUE);
        reg_delete_value(RUN_SUBKEY, RUN_START);
    }
    set_keep_running(&exe, opts.restart_after_crash)?;

    on_progress(0.80, "Adding shortcuts...");
    let dir = opts.install_dir.to_string_lossy();
    let dir = dir.trim_end_matches('\\');
    let uninstall_args = format!("--uninstall --dir=\"{dir}\"");
    if let Some(menu) = start_menu_folder() {
        create_shortcut(&menu.join("RustBar.lnk"), &exe, None, &bin_dir, "RustBar", &exe)?;
        create_shortcut(
            &menu.join("Uninstall RustBar.lnk"),
            &uninstaller,
            Some(&uninstall_args),
            &opts.install_dir,
            "Remove RustBar and bring back the Windows taskbar",
            &uninstaller,
        )?;
    }

    on_progress(0.90, "Registering in Installed apps...");
    let command = format!("\"{}\" {uninstall_args}", uninstaller.display());
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayName"), "RustBar")?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayVersion"), env!("CARGO_PKG_VERSION"))?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("Publisher"), "RustBar")?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("InstallLocation"), &opts.install_dir.to_string_lossy())?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayIcon"), &format!("\"{}\",0", exe.display()))?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("UninstallString"), &command)?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("QuietUninstallString"), &format!("{command} --silent"))?;
    let size_kb = (programs.iter().map(|p| p.data.len()).sum::<usize>() / 1024).max(1) as u32;
    reg_set_dword(UNINSTALL_SUBKEY, "EstimatedSize", size_kb)?;
    reg_set_dword(UNINSTALL_SUBKEY, "NoModify", 1)?;
    reg_set_dword(UNINSTALL_SUBKEY, "NoRepair", 1)?;

    rustbar_core::i18n::save_language_setting(&opts.language);
    rustbar_core::i18n::broadcast_language_changed();

    if opts.launch_after_install {
        on_progress(0.97, "Starting RustBar...");
        shell_launch(&start, None);
        shell_launch(&exe, None);
    }

    on_progress(1.0, "Installed.");
    Ok(InstallSummary { bin_dir })
}

/// Removes RustBar and puts Windows' taskbar back. Returns `true` if the running program is
/// inside the install folder and has to delete itself on exit.
pub fn run_uninstall(
    opts: &InstallOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<bool, String> {
    let bin_dir = opts.install_dir.join("bin");
    let exe = bin_dir.join(PROGRAMS[0]);

    on_progress(0.15, "Closing RustBar...");
    set_keep_running(&exe, false)?;
    stop_running_programs();

    on_progress(0.35, "Restoring the Windows taskbar...");
    if exe.is_file() {
        if let Ok(mut child) = Command::new(&exe)
            .arg("--restore-native")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(80));
            }
            let _ = child.kill();
        }
    }

    on_progress(0.60, "Removing shortcuts...");
    reg_delete_value(RUN_SUBKEY, RUN_VALUE);
    reg_delete_value(RUN_SUBKEY, RUN_START);
    if let Some(menu) = start_menu_folder() {
        let _ = fs::remove_dir_all(menu);
    }
    reg_delete_tree(UNINSTALL_SUBKEY);
    reg_delete_tree(APP_SUBKEY);

    on_progress(0.85, "Removing files...");
    if bin_dir.exists() {
        fs::remove_dir_all(&bin_dir)
            .map_err(|e| format!("failed removing {}: {e}", bin_dir.display()))?;
    }
    if opts.remove_user_data {
        for name in SETTINGS_FILES {
            let _ = fs::remove_file(opts.install_dir.join(name));
        }
    }

    let inside = std::env::current_exe()
        .ok()
        .and_then(|me| {
            let me = fs::canonicalize(me).ok()?;
            let dir = fs::canonicalize(&opts.install_dir).ok()?;
            Some(me.starts_with(dir))
        })
        .unwrap_or(false);
    if !inside {
        let _ = fs::remove_file(opts.install_dir.join(UNINSTALLER));
        let _ = fs::remove_dir(&opts.install_dir);
    }

    on_progress(1.0, "Removed.");
    Ok(inside)
}

/// Deletes the running uninstaller, and the install folder if it is then empty.
pub fn schedule_self_delete(install_dir: &Path) {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    // The paths travel as environment variables and are read with delayed expansion, so no
    // character in them (`&`, `%`, `^`) is ever taken as part of the command.
    let script = "ping 127.0.0.1 -n 3 >nul & del /F /Q \"!RUSTBAR_SELF!\" & rmdir /Q \"!RUSTBAR_DIR!\"";
    let _ = Command::new("cmd.exe")
        .raw_arg(format!("/V:ON /S /C \"{script}\""))
        .env("RUSTBAR_SELF", &me)
        .env("RUSTBAR_DIR", install_dir)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_runs_the_program_every_minute_and_escapes_its_path() {
        let xml = task_xml(Path::new(r"C:\Users\Tom & Jo\rustbar.exe"));
        assert!(xml.contains(r"<Command>C:\Users\Tom &amp; Jo\rustbar.exe</Command>"));
        assert!(xml.contains("<Arguments>--keep-running</Arguments>"));
        assert!(xml.contains("<Interval>PT1M</Interval>"));
    }
}
