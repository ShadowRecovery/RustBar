use crate::win_util::{read_hkcu_dword, write_hkcu_dword};
use rust_taskbar::model::{format_clock_time, NotificationEntry, NotificationSource};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};

const HKCU_TASKBAR_SUBKEY: &str = "Software\\WinLite\\Taskbar";
const DND_VALUE_NAME: &str = "DoNotDisturb";
const MAX_LOCAL_NOTIFICATIONS: usize = 64;
const WINRT_ID_TAG: u64 = 0x8000_0000_0000_0000;

/// Merged notification center state combining WinRT toast notifications with local entries
/// (tray balloons, focus timer completions).
pub struct NotificationCenterState {
    pub items: Vec<NotificationEntry>,
    pub dnd_enabled: bool,
    pub winrt_available: bool,
    next_local_id: u64,
    winrt_items: Vec<NotificationEntry>,
    local_items: Vec<NotificationEntry>,
}

impl Default for NotificationCenterState {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationCenterState {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            dnd_enabled: read_dnd_enabled(),
            winrt_available: false,
            next_local_id: 1,
            winrt_items: Vec::new(),
            local_items: Vec::new(),
        }
    }

    pub fn replace_winrt(&mut self, available: bool, winrt: Vec<NotificationEntry>) {
        self.winrt_available = available;
        self.winrt_items = winrt;
        self.rebuild_items();
    }

    pub fn push_local(
        &mut self,
        app_name: String,
        title: String,
        body: String,
        source: NotificationSource,
        time_label: String,
    ) -> u64 {
        let id = self.next_local_id;
        self.next_local_id = self.next_local_id.wrapping_add(1).max(1);
        self.local_items.insert(
            0,
            NotificationEntry {
                id,
                winrt_id: None,
                app_name,
                title,
                body,
                time_label,
                source,
            },
        );
        self.local_items.truncate(MAX_LOCAL_NOTIFICATIONS);
        self.rebuild_items();
        id
    }

    pub fn dismiss_local(&mut self, id: u64) {
        let prev = self.local_items.len();
        self.local_items.retain(|n| n.id != id);
        if self.local_items.len() != prev {
            self.rebuild_items();
        }
    }

    pub fn dismiss_winrt_cached(&mut self, winrt_id: u32) {
        let prev = self.winrt_items.len();
        self.winrt_items.retain(|n| n.winrt_id != Some(winrt_id));
        if self.winrt_items.len() != prev {
            self.rebuild_items();
        }
    }

    pub fn clear_all(&mut self) {
        self.local_items.clear();
        self.winrt_items.clear();
        self.rebuild_items();
    }

    #[allow(dead_code)]
    pub fn unread_count(&self) -> usize {
        self.items.len()
    }

    fn rebuild_items(&mut self) {
        self.items.clear();
        self.items
            .reserve(self.local_items.len() + self.winrt_items.len());
        self.items.extend(self.local_items.iter().cloned());
        self.items.extend(self.winrt_items.iter().cloned());
    }
}

/// Reads Do Not Disturb preference from `HKCU\Software\WinLite\Taskbar\DoNotDisturb`.
pub fn read_dnd_enabled() -> bool {
    read_hkcu_dword(HKCU_TASKBAR_SUBKEY, DND_VALUE_NAME).unwrap_or(0) != 0
}

/// Persists Do Not Disturb preference to `HKCU\Software\WinLite\Taskbar\DoNotDisturb`.
pub fn write_dnd_enabled(enabled: bool) {
    let _ = write_hkcu_dword(HKCU_TASKBAR_SUBKEY, DND_VALUE_NAME, u32::from(enabled));
}

/// Returns the current local time formatted concisely (e.g. `"11:20 PM"`).
pub fn format_current_time_short() -> String {
    let st = unsafe { GetLocalTime() };
    format_clock_time(st.wHour, st.wMinute, st.wSecond, false, false)
}

fn current_filetime_100ns() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) as i64
}

fn format_relative_time(created_100ns: i64, now_100ns: i64) -> String {
    if now_100ns <= created_100ns {
        return "Just now".to_string();
    }
    let diff_secs = (now_100ns - created_100ns) / 10_000_000;
    if diff_secs < 60 {
        "Just now".to_string()
    } else if diff_secs < 3600 {
        format!("{}m ago", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{}h ago", diff_secs / 3600)
    } else {
        format!("{}d ago", diff_secs / 86_400)
    }
}

/// Queries active Windows toast notifications directly on the caller's MTA thread.
/// Never prompts for permission during background polling; returns `(false, [])` when access
/// is `Unspecified`, `Denied`, or unsupported on the host OS build.
pub fn query_winrt_notifications() -> (bool, Vec<NotificationEntry>) {
    let Ok(listener) = UserNotificationListener::Current() else {
        return (false, Vec::new());
    };
    let Ok(status) = listener.GetAccessStatus() else {
        return (false, Vec::new());
    };
    if status != UserNotificationListenerAccessStatus::Allowed {
        return (false, Vec::new());
    }
    let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
        return (false, Vec::new());
    };
    let Ok(list) = op.get() else {
        return (false, Vec::new());
    };

    let toast_generic = KnownNotificationBindings::ToastGeneric().ok();
    let now_100ns = current_filetime_100ns();
    let len = list.Size().unwrap_or(0);
    let mut timestamped: Vec<(i64, NotificationEntry)> = Vec::with_capacity(len as usize);

    for i in 0..len {
        let Ok(un) = list.GetAt(i) else {
            continue;
        };
        let Ok(winrt_id) = un.Id() else {
            continue;
        };
        let created_100ns = un.CreationTime().map(|dt| dt.UniversalTime).unwrap_or(now_100ns);
        let app_name = un
            .AppInfo()
            .and_then(|a| a.DisplayInfo())
            .and_then(|d| d.DisplayName())
            .map(|s| s.to_string_lossy())
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Notification".to_string());

        let mut lines: Vec<String> = Vec::new();
        if let Some(binding_name) = toast_generic.as_ref() {
            if let Ok(binding) = un
                .Notification()
                .and_then(|n| n.Visual())
                .and_then(|v| v.GetBinding(binding_name))
            {
                if let Ok(texts) = binding.GetTextElements() {
                    let tlen = texts.Size().unwrap_or(0);
                    for j in 0..tlen {
                        if let Ok(t) = texts.GetAt(j).and_then(|el| el.Text()) {
                            let s = t.to_string_lossy();
                            let trimmed = s.trim();
                            if !trimmed.is_empty() {
                                lines.push(trimmed.to_string());
                            }
                        }
                    }
                }
            }
        }

        let title = lines
            .first()
            .cloned()
            .unwrap_or_else(|| app_name.clone());
        let body = if lines.len() > 1 {
            lines[1..].join("\n")
        } else {
            String::new()
        };

        timestamped.push((
            created_100ns,
            NotificationEntry {
                id: WINRT_ID_TAG | (winrt_id as u64),
                winrt_id: Some(winrt_id),
                app_name,
                title,
                body,
                time_label: format_relative_time(created_100ns, now_100ns),
                source: NotificationSource::WinRt,
            },
        ));
    }

    timestamped.sort_by(|a, b| b.0.cmp(&a.0));
    let entries = timestamped.into_iter().map(|(_, e)| e).collect();
    (true, entries)
}

/// Explicitly requests `UserNotificationListener` access (may display a system permission prompt).
/// Call only from an explicit user action, never from a background poll.
#[allow(dead_code)]
pub fn request_winrt_notification_access() -> bool {
    let Ok(listener) = UserNotificationListener::Current() else {
        return false;
    };
    let Ok(op) = listener.RequestAccessAsync() else {
        return false;
    };
    matches!(op.get(), Ok(UserNotificationListenerAccessStatus::Allowed))
}

/// Removes a single WinRT toast notification by ID on the caller's MTA thread.
pub fn dismiss_winrt_notification(winrt_id: u32) {
    if let Ok(listener) = UserNotificationListener::Current() {
        let _ = listener.RemoveNotification(winrt_id);
    }
}

/// Clears all WinRT toast notifications on the caller's MTA thread.
pub fn clear_winrt_notifications() {
    if let Ok(listener) = UserNotificationListener::Current() {
        let _ = listener.ClearNotifications();
    }
}
