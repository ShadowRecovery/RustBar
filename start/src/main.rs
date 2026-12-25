#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod d2d;
#[cfg(windows)]
mod guardian;
#[cfg(windows)]
mod indexer;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod win_util;

#[cfg(windows)]
fn main() {
    std::panic::set_hook(Box::new(|info| {
        let log_dir = rustbar_start::config::Config::data_dir();
        let _ = std::fs::create_dir_all(&log_dir);
        let msg = format!("{info}\n");
        let _ = std::fs::write(log_dir.join("last_panic.log"), msg);
    }));
    use parking_lot::Mutex;
    use rustbar_start::config::{load_mru, Config};
    use rustbar_start::search::SearchIndex;
    use std::ffi::c_void;
    use std::sync::Arc;
    use std::time::Instant;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, SendMessageW, WM_COPYDATA};

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--block-searchhost") {
        // Exits immediately with zero UI/RAM when used as an IFEO blocker for SearchHost.exe.
        return;
    }
    if args.iter().any(|a| a == "--self-test") {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        let out_path = args
            .windows(2)
            .find(|w| w[0] == "--self-test-out")
            .map(|w| w[1].clone());

        let cfg = Config::load_or_create();
        let t0 = Instant::now();
        let entries = indexer::build_index(&cfg);
        let index_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let idx = SearchIndex::new(entries, load_mru());

        let q_t0 = Instant::now();
        let r_app = idx.query("notepad", cfg.max_results, false);
        let r_sys = idx.query("display", cfg.max_results, false);
        let r_calc = idx.query("2+2*10", cfg.max_results, false);
        let query_us = q_t0.elapsed().as_secs_f64() * 1_000_000.0 / 3.0;

        let (ws_mb, priv_mb) = win_util::get_memory_usage_mb();
        let report = format!(
            "RustBar Start self-test OK\n\
             Indexed entries: {}\n\
             Index build time: {:.1} ms\n\
             Avg query latency: {:.1} us\n\
             Memory: {:.2} MB WorkingSet / {:.2} MB Private\n\
             Sample 'notepad': {}\n\
             Sample 'display': {}\n\
             Sample '2+2*10': {}\n",
            idx.len(),
            index_ms,
            query_us,
            ws_mb,
            priv_mb,
            r_app.first().map(|r| r.entry.name.as_str()).unwrap_or("<none>"),
            r_sys.first().map(|r| r.entry.name.as_str()).unwrap_or("<none>"),
            r_calc.first().map(|r| r.entry.launch_target.as_str()).unwrap_or("<none>"),
        );

        if let Some(path) = out_path {
            let _ = std::fs::write(path, &report);
        }
        print!("{report}");
        return;
    }

    let spotlight_flag = args.iter().any(|a| a == "--spotlight");
    let dir_scope = args
        .windows(2)
        .find(|w| w[0] == "--dir")
        .map(|w| w[1].trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty());
    let start_spotlight = spotlight_flag || dir_scope.is_some();

    // Single-instance check: if already running, wake existing window (with optional --dir or --spotlight).
    let mutex_name = win_util::to_wide(rustbar_core::keep::START.mutex);
    let _mutex_handle = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let class_w = win_util::to_wide(ui::WINDOW_CLASS_NAME);
        if let Ok(existing_hwnd) = unsafe { FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR::null()) } {
            if !existing_hwnd.0.is_null() {
                if let Some(scope) = dir_scope {
                    let bytes = scope.as_bytes();
                    let cds = COPYDATASTRUCT {
                        dwData: ui::COPYDATA_SHOW_DIR,
                        cbData: bytes.len() as u32,
                        lpData: bytes.as_ptr() as *mut c_void,
                    };
                    unsafe {
                        let _ = SendMessageW(
                            existing_hwnd,
                            WM_COPYDATA,
                            WPARAM(0),
                            LPARAM(&cds as *const _ as isize),
                        );
                    }
                } else if spotlight_flag {
                    let cds = COPYDATASTRUCT {
                        dwData: ui::COPYDATA_SHOW_SPOTLIGHT,
                        cbData: 0,
                        lpData: std::ptr::null_mut(),
                    };
                    unsafe {
                        let _ = SendMessageW(
                            existing_hwnd,
                            WM_COPYDATA,
                            WPARAM(0),
                            LPARAM(&cds as *const _ as isize),
                        );
                    }
                } else {
                    unsafe {
                        let _ = PostMessageW(existing_hwnd, ui::WM_APP_SHOW, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
        return;
    }
    rustbar_core::keep::START.started();

    let cfg = Config::load_or_create();
    let mru = load_mru();
    let cached_entries = rustbar_start::cache::load_default_cache().unwrap_or_default();
    let index = Arc::new(Mutex::new(SearchIndex::new(cached_entries, mru)));

    if let Err(err) = ui::run_gui(cfg, index, dir_scope, start_spotlight) {
        eprintln!("RustBar Start error: {err}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    println!("quicksearch binary targets Windows (x86_64 / i686 / aarch64). Run `cargo test --lib` on Linux.");
}
