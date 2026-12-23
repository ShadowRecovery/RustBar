#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod sys;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    use win_lite_core::win_util::{get_memory_usage_mb, to_wide};
    use win_lite_settings::state::{SettingsTab, SuiteSettings};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--self-test") {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        let s = SuiteSettings::load();
        let (ws_mb, priv_mb) = get_memory_usage_mb();
        let rows = sys::query_suite_ram();
        println!("Win-Lite Settings self-test OK");
        println!("Active theme: {}", s.theme.as_str());
        println!("QuickSearch hotkey: {}", s.quicksearch.hotkey);
        println!("Taskbar height: {} px ({:?})", s.taskbar.height_px, s.taskbar.position);
        println!("Explorer zoom: {:.0}%", s.explorer.zoom_scale * 100.0);
        println!("Memory: {ws_mb:.2} MB WS / {priv_mb:.2} MB Private");
        for row in rows {
            println!(
                "  {} ({}): running={}, ws={:.2} MB, priv={:.2} MB",
                row.name, row.exe, row.running, row.ws_mb, row.priv_mb
            );
        }
        return;
    }

    let initial_tab = args
        .windows(2)
        .find(|w| w[0] == "--tab")
        .and_then(|w| SettingsTab::parse(&w[1]))
        .unwrap_or(SettingsTab::Appearance);

    let mutex_w = to_wide("Local\\WinLiteSettingsSingleInstanceMutex");
    let _mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_w.as_ptr())) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let cls_w = to_wide(ui::WINDOW_CLASS_NAME);
        if let Ok(existing) = unsafe { FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) } {
            if !existing.0.is_null() {
                unsafe {
                    let _ = ShowWindow(existing, SW_RESTORE);
                    let _ = SetForegroundWindow(existing);
                }
                return;
            }
        }
    }

    if let Err(err) = ui::run(initial_tab) {
        eprintln!("Win-Lite Settings error: {err}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    println!("win-lite-settings binary targets Windows (x86_64 / i686 / aarch64). Run `cargo test --lib` on Linux.");
}
