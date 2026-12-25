//! Brings the taskbar back after a crash.
//!
//! The taskbar leaves a note in a volatile registry key while it runs. A crash leaves the note
//! behind, quitting removes it, and Windows wipes the key at sign-out. A scheduled task, set up
//! by the installer, runs `rustbar.exe --keep-running` every minute, which starts the
//! taskbar again if there is a note but no process.

use crate::win_util::to_wide;
use std::os::windows::process::CommandExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};

/// Scheduled tasks run below normal priority, which would make animations stutter.
const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;

pub struct App {
    note: &'static str,
    /// Held for as long as the app runs, and released by Windows however it ends.
    pub mutex: &'static str,
}

pub const TASKBAR: App = App {
    note: "taskbar",
    mutex: "Local\\RustBarSingleInstanceMutex",
};

impl App {
    /// Call once this is known to be the only copy running.
    pub fn started(&self) {
        let name = to_wide(self.note);
        with_notes(|key| unsafe {
            let _ = RegSetValueExW(key, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(&[0, 0]));
        });
    }

    /// Call when the app closes because it was asked to, so that it stays closed.
    pub fn quit(&self) {
        let name = to_wide(self.note);
        with_notes(|key| unsafe {
            let _ = RegDeleteValueW(key, PCWSTR(name.as_ptr()));
        });
    }

    fn crashed(&self) -> bool {
        self.has_note() && !self.is_running()
    }

    fn has_note(&self) -> bool {
        let name = to_wide(self.note);
        with_notes(|key| unsafe {
            RegQueryValueExW(key, PCWSTR(name.as_ptr()), None, None, None, None) == ERROR_SUCCESS
        })
        .unwrap_or(false)
    }

    fn is_running(&self) -> bool {
        let name = to_wide(self.mutex);
        unsafe {
            OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr()))
                .map(|handle| {
                    let _ = CloseHandle(handle);
                })
                .is_ok()
        }
    }
}

pub const START: App = App {
    note: "start",
    mutex: "Local\\RustBarStartSingleInstanceMutex",
};

/// Starts whichever of the two programs crashed, from the folder this one is in.
pub fn revive() {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    for (app, exe) in [(TASKBAR, "rustbar.exe"), (START, "rustbar-start.exe")] {
        if app.crashed() {
            let _ = std::process::Command::new(me.with_file_name(exe))
                .creation_flags(NORMAL_PRIORITY_CLASS)
                .spawn();
        }
    }
}

fn with_notes<T>(use_key: impl FnOnce(HKEY) -> T) -> Option<T> {
    let path = to_wide("Software\\RustBarRunning");
    let mut key = HKEY::default();
    unsafe {
        let opened = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            None,
            &mut key,
            None,
        );
        if opened != ERROR_SUCCESS {
            return None;
        }
        let result = use_key(key);
        let _ = RegCloseKey(key);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_crash_leaves_the_taskbar_to_revive() {
        let app = App {
            note: "keep-test",
            mutex: "Local\\RustBarKeepTestNeverHeld",
        };
        assert!(!app.crashed(), "never started");
        app.started();
        assert!(app.crashed(), "started, then gone without quitting");
        app.quit();
        assert!(!app.crashed(), "quit on purpose");
    }
}
