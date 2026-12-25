use parking_lot::Mutex;
use rustbar_start::config::Config;
use rustbar_start::model::{EntryKind, IndexEntry};
use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::copy_nonoverlapping;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
    KEY_SET_VALUE, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHChangeNotify, SHCreateItemFromParsingName, SHGetFileInfoW,
    ShellExecuteW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, DestroyIcon, GetForegroundWindow, GetIconInfo,
    GetWindowThreadProcessId, LoadIconW, LoadImageW, PostMessageW, SendMessageTimeoutW,
    SetForegroundWindow, ASFW_ANY, HICON, HWND_BROADCAST, ICONINFO, IDI_APPLICATION, IMAGE_ICON,
    LR_DEFAULTCOLOR, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, WM_SETTINGCHANGE,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "RustBar Start";
const CF_UNICODETEXT_ID: u32 = 13;

pub use rustbar_core::win_util::{
    apply_acrylic_glass, apply_window_shape, get_memory_usage_mb, hbitmap_to_pbgra,
    query_memory_status, to_wide, trim_working_set, WindowShape,
};
pub use rustbar_core::d2d::IconPixels;

pub fn force_foreground(hwnd: HWND) {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

/// Loads embedded resource icon #1 at the requested pixel size, falling back to `IDI_APPLICATION`.
pub fn load_embedded_app_icon(size: i32) -> HICON {
    unsafe {
        if let Ok(h) = LoadImageW(
            module_handle(),
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) {
            if !h.0.is_null() {
                return HICON(h.0);
            }
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

enum IconTarget {
    Entry(IndexEntry),
    RawPath(String),
}

struct IconRequest {
    key: (String, i32),
    target: IconTarget,
}

struct IconMap {
    cap: usize,
    icons: HashMap<(String, i32), Option<Arc<IconPixels>>>,
    order: VecDeque<(String, i32)>,
    pending: HashSet<(String, i32)>,
}

/// Non-blocking icon cache backed by a dedicated COM STA worker thread extracting premultiplied
/// BGRA pixels so Direct2D `WM_PAINT` never blocks or pumps COM messages on the UI thread.
pub struct AsyncIconStore {
    map: Arc<Mutex<IconMap>>,
    tx: Sender<IconRequest>,
}

impl AsyncIconStore {
    pub fn new(notify_hwnd: HWND, notify_msg: u32) -> Self {
        let map = Arc::new(Mutex::new(IconMap {
            cap: 256,
            icons: HashMap::new(),
            order: VecDeque::new(),
            pending: HashSet::new(),
        }));
        let (tx, rx) = mpsc::channel::<IconRequest>();
        let worker_map = Arc::clone(&map);
        let hwnd_raw = notify_hwnd.0 as isize;
        let pending_repaint = Arc::new(AtomicBool::new(false));
        let worker_repaint = Arc::clone(&pending_repaint);

        std::thread::spawn(move || {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
            while let Ok(req) = rx.recv() {
                let mut batch = vec![req];
                while batch.len() < 24 {
                    match rx.try_recv() {
                        Ok(more) => batch.push(more),
                        Err(_) => break,
                    }
                }

                for item in batch {
                    let pixels = match &item.target {
                        IconTarget::Entry(e) => extract_entry_pixels(e, item.key.1),
                        IconTarget::RawPath(p) => extract_path_pixels(p, item.key.1),
                    }
                    .map(Arc::new);

                    let mut g = worker_map.lock();
                    g.pending.remove(&item.key);
                    if !g.icons.contains_key(&item.key) && g.icons.len() >= g.cap {
                        if let Some(evict) = g.order.pop_front() {
                            g.icons.remove(&evict);
                        }
                    }
                    g.order.retain(|k| k != &item.key);
                    g.order.push_back(item.key.clone());
                    g.icons.insert(item.key, pixels);
                }

                if !worker_repaint.swap(true, Ordering::SeqCst) {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            notify_msg,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    worker_repaint.store(false, Ordering::SeqCst);
                }
            }
            if com_ok {
                unsafe { CoUninitialize() };
            }
        });

        Self { map, tx }
    }

    pub fn get_or_queue(&self, entry: &IndexEntry, size: i32) -> Option<(String, Arc<IconPixels>)> {
        let base_key = icon_cache_key(entry);
        let key = (base_key.clone(), size);
        let mut g = self.map.lock();
        if let Some(cached) = g.icons.get(&key) {
            return cached
                .as_ref()
                .map(|px| (format!("{base_key}@{size}"), Arc::clone(px)));
        }
        if g.pending.insert(key.clone()) {
            let _ = self.tx.send(IconRequest {
                key,
                target: IconTarget::Entry(entry.clone()),
            });
        }
        None
    }

    pub fn get_or_queue_path(&self, path: &str, size: i32) -> Option<(String, Arc<IconPixels>)> {
        let base_key = format!("raw:{}", path.to_ascii_lowercase());
        let key = (base_key.clone(), size);
        let mut g = self.map.lock();
        if let Some(cached) = g.icons.get(&key) {
            return cached
                .as_ref()
                .map(|px| (format!("{base_key}@{size}"), Arc::clone(px)));
        }
        if g.pending.insert(key.clone()) {
            let _ = self.tx.send(IconRequest {
                key,
                target: IconTarget::RawPath(path.to_string()),
            });
        }
        None
    }

    pub fn clear(&self) {
        let mut g = self.map.lock();
        g.icons.clear();
        g.order.clear();
        g.pending.clear();
    }
}

fn icon_cache_key(entry: &IndexEntry) -> String {
    match entry.kind {
        EntryKind::Dir => "__DIR__".to_string(),
        EntryKind::Calc => "__CALC__".to_string(),
        EntryKind::Command => {
            if entry.launch_target == "wt.exe" {
                "__WT__".to_string()
            } else if entry.launch_target == "powershell.exe" || entry.launch_target.starts_with("ps:") {
                "__PS__".to_string()
            } else {
                "__CMD__".to_string()
            }
        }
        EntryKind::Clipboard => "__CLIP__".to_string(),
        EntryKind::Window => {
            let exe = entry
                .launch_target
                .split('|')
                .nth(1)
                .unwrap_or("")
                .trim();
            if !exe.is_empty() {
                format!("winexe:{}", exe.to_ascii_lowercase())
            } else {
                "__WIN__".to_string()
            }
        }
        EntryKind::Url | EntryKind::WebSearch => "__URL__".to_string(),
        EntryKind::UwpApp => format!("uwp:{}", entry.launch_target.to_ascii_lowercase()),
        EntryKind::Action => format!("act:{}", entry.launch_target.to_ascii_lowercase()),
        EntryKind::App | EntryKind::Recent => {
            format!("path:{}", entry.launch_target.to_ascii_lowercase())
        }
        EntryKind::File => {
            let ext = Path::new(&entry.launch_target)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url") {
                format!("path:{}", entry.launch_target.to_ascii_lowercase())
            } else {
                format!("ext:{ext}")
            }
        }
    }
}

fn extract_path_pixels(path: &str, size: i32) -> Option<IconPixels> {
    extract_via_shell_item(path, size).or_else(|| {
        query_shfi_pixels(
            path,
            FILE_ATTRIBUTE_DIRECTORY,
            SHGFI_ICON | if size >= 28 { SHGFI_LARGEICON } else { SHGFI_SMALLICON },
        )
    })
}

fn extract_entry_pixels(entry: &IndexEntry, size: i32) -> Option<IconPixels> {
    let size_flag = if size >= 28 { SHGFI_LARGEICON } else { SHGFI_SMALLICON };

    match entry.kind {
        EntryKind::UwpApp => {
            let parsing = format!("shell:AppsFolder\\{}", entry.launch_target);
            if let Some(px) = extract_via_shell_item(&parsing, size) {
                return Some(px);
            }
        }
        EntryKind::App | EntryKind::Recent => {
            if let Some(px) = extract_via_shell_item(&entry.launch_target, size) {
                return Some(px);
            }
        }
        EntryKind::Dir => {
            if let Some(px) = extract_via_shell_item(&entry.launch_target, size) {
                return Some(px);
            }
            return query_shfi_pixels(
                "folder",
                FILE_ATTRIBUTE_DIRECTORY,
                SHGFI_ICON | size_flag | SHGFI_USEFILEATTRIBUTES,
            );
        }
        EntryKind::File => {
            if let Some(px) = extract_via_shell_item(&entry.launch_target, size) {
                return Some(px);
            }
            let ext = Path::new(&entry.launch_target)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            let dummy = if ext.is_empty() {
                "file".to_string()
            } else {
                format!("file.{ext}")
            };
            return query_shfi_pixels(
                &dummy,
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_ICON | size_flag | SHGFI_USEFILEATTRIBUTES,
            );
        }
        EntryKind::Action => {
            if entry.launch_target == "action:open-this-pc" {
                if let Some(exp) = Config::default().resolved_file_explorer() {
                    if let Some(px) = extract_via_shell_item(&exp, size) {
                        return Some(px);
                    }
                }
            }
            if entry.launch_target.starts_with("ms-settings:") {
                if let Some(px) = extract_via_shell_item(
                    "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
                    size,
                ) {
                    return Some(px);
                }
            }
            if entry.launch_target == "wt.exe" {
                if let Some(px) = extract_via_shell_item(
                    "shell:AppsFolder\\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
                    size,
                ) {
                    return Some(px);
                }
            }
            let fallback_target = if entry.launch_target.ends_with(".exe")
                || entry.launch_target.ends_with(".msc")
                || entry.launch_target.ends_with(".cpl")
            {
                entry.launch_target.as_str()
            } else {
                "C:\\Windows\\System32\\imageres.dll"
            };
            if let Some(px) =
                query_shfi_pixels(fallback_target, FILE_ATTRIBUTE_NORMAL, SHGFI_ICON | size_flag)
            {
                return Some(px);
            }
        }
        EntryKind::Command => {
            if entry.launch_target == "wt.exe" {
                if let Some(px) = extract_via_shell_item(
                    "shell:AppsFolder\\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
                    size,
                ) {
                    return Some(px);
                }
            }
            if entry.launch_target == "powershell.exe" || entry.launch_target.starts_with("ps:") {
                if let Some(px) = query_shfi_pixels(
                    "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
                    FILE_ATTRIBUTE_NORMAL,
                    SHGFI_ICON | size_flag,
                ) {
                    return Some(px);
                }
            }
            if let Some(px) = query_shfi_pixels(
                "C:\\Windows\\System32\\cmd.exe",
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_ICON | size_flag,
            ) {
                return Some(px);
            }
        }
        EntryKind::Window => {
            let exe = entry
                .launch_target
                .split('|')
                .nth(1)
                .unwrap_or("")
                .trim();
            if !exe.is_empty() {
                if let Some(px) = extract_via_shell_item(exe, size)
                    .or_else(|| query_shfi_pixels(exe, FILE_ATTRIBUTE_NORMAL, SHGFI_ICON | size_flag))
                {
                    return Some(px);
                }
            }
            if let Some(px) = query_shfi_pixels(
                "C:\\Windows\\System32\\imageres.dll",
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_ICON | size_flag,
            ) {
                return Some(px);
            }
        }
        EntryKind::Clipboard => {
            if let Some(px) = query_shfi_pixels(
                "C:\\Windows\\System32\\clip.exe",
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_ICON | size_flag,
            ) {
                return Some(px);
            }
        }
        EntryKind::Calc => {
            if let Some(px) = extract_via_shell_item(
                "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
                size,
            ) {
                return Some(px);
            }
        }
        EntryKind::Url | EntryKind::WebSearch => {
            if let Some(px) = query_shfi_pixels(
                "link.url",
                FILE_ATTRIBUTE_NORMAL,
                SHGFI_ICON | size_flag | SHGFI_USEFILEATTRIBUTES,
            ) {
                return Some(px);
            }
        }
    }

    query_shfi_pixels(
        "file",
        FILE_ATTRIBUTE_NORMAL,
        SHGFI_ICON | size_flag | SHGFI_USEFILEATTRIBUTES,
    )
}

fn extract_via_shell_item(path: &str, size: i32) -> Option<IconPixels> {
    let wide = to_wide(path);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let sz = SIZE { cx: size, cy: size };
        let hbitmap: HBITMAP = factory
            .GetImage(sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let px = hbitmap_to_pbgra(hbitmap);
        let _ = DeleteObject(hbitmap);
        px
    }
}

fn query_shfi_pixels(
    target: &str,
    attr: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
    flags: windows::Win32::UI::Shell::SHGFI_FLAGS,
) -> Option<IconPixels> {
    let mut shfi = SHFILEINFOW::default();
    let wide = to_wide(target);
    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attr,
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    let hicon = shfi.hIcon;
    if res != 0 && !hicon.is_invalid() {
        let px = unsafe { hicon_to_pbgra(hicon) };
        unsafe {
            let _ = DestroyIcon(hicon);
        }
        px
    } else {
        None
    }
}

unsafe fn hicon_to_pbgra(hicon: HICON) -> Option<IconPixels> {
    let mut ii = ICONINFO::default();
    if GetIconInfo(hicon, &mut ii).is_err() {
        return None;
    }
    let res = if !ii.hbmColor.is_invalid() {
        hbitmap_to_pbgra(ii.hbmColor)
    } else if !ii.hbmMask.is_invalid() {
        hbitmap_to_pbgra(ii.hbmMask)
    } else {
        None
    };
    if !ii.hbmColor.is_invalid() {
        let _ = DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.is_invalid() {
        let _ = DeleteObject(ii.hbmMask);
    }
    res
}

fn ensure_hkcu_dword(subkey: &str, name: &str, desired: u32) -> bool {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(name);
    unsafe {
        let mut hkey = zeroed();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }
        let mut cur: u32 = 0;
        let mut sz = size_of::<u32>() as u32;
        let mut rtype = REG_DWORD;
        let matches = RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut rtype),
            Some(&mut cur as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok()
            && rtype == REG_DWORD
            && cur == desired;

        let mut changed = false;
        if !matches {
            let bytes =
                std::slice::from_raw_parts(&desired as *const u32 as *const u8, size_of::<u32>());
            if RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_DWORD, Some(bytes)).is_ok() {
                changed = true;
            }
        }
        let _ = RegCloseKey(hkey);
        changed
    }
}

fn ensure_hkcu_sz(subkey: &str, name: Option<&str>, desired: &str) -> bool {
    let subkey_w = to_wide(subkey);
    let name_w = name.map(to_wide);
    let name_ptr = name_w
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());

    unsafe {
        let mut hkey = zeroed();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return false;
        }

        let mut buf = [0u16; 512];
        let mut bytes_sz = (buf.len() * size_of::<u16>()) as u32;
        let mut rtype = REG_SZ;
        let matches = RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&mut rtype),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut bytes_sz),
        )
        .is_ok()
            && rtype == REG_SZ
            && {
                let u16_len = (bytes_sz as usize) / size_of::<u16>();
                let nul = buf[..u16_len].iter().position(|&c| c == 0).unwrap_or(u16_len);
                String::from_utf16_lossy(&buf[..nul]) == desired
            };

        let mut changed = false;
        if !matches {
            let wide = to_wide(desired);
            let bytes = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * size_of::<u16>(),
            );
            if RegSetValueExW(hkey, name_ptr, 0, REG_SZ, Some(bytes)).is_ok() {
                changed = true;
            }
        }
        let _ = RegCloseKey(hkey);
        changed
    }
}

fn read_hkcu_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let name_ptr = name_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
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
            return None;
        }
        let mut bytes_sz = 0u32;
        let mut rtype = REG_SZ;
        if RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&mut rtype),
            None,
            Some(&mut bytes_sz),
        )
        .is_err()
            || (rtype != REG_SZ && rtype != REG_EXPAND_SZ)
        {
            let _ = RegCloseKey(hkey);
            return None;
        }
        if bytes_sz == 0 {
            let _ = RegCloseKey(hkey);
            return Some(String::new());
        }
        let u16_cap = (bytes_sz as usize + 1) / size_of::<u16>();
        let mut buf = vec![0u16; u16_cap];
        let ok = RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&mut rtype),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut bytes_sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok || (rtype != REG_SZ && rtype != REG_EXPAND_SZ) {
            return None;
        }
        let u16_len = (bytes_sz as usize / size_of::<u16>()).min(buf.len());
        let nul = buf[..u16_len]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(u16_len);
        Some(String::from_utf16_lossy(&buf[..nul]))
    }
}

fn delete_hkcu_value(subkey: &str, value_name: &str) -> bool {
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
        .is_err()
        {
            return false;
        }
        let deleted = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr())).is_ok();
        let _ = RegCloseKey(hkey);
        deleted
    }
}

fn delete_empty_hkcu_key(subkey: &str) {
    let subkey_w = to_wide(subkey);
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
            return;
        }
        let mut subkeys = 0u32;
        let mut values = 0u32;
        let ok = RegQueryInfoKeyW(
            hkey,
            PWSTR::null(),
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && subkeys == 0 && values == 0 {
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()));
        }
    }
}

fn is_rustbar_explorer_cmd(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("rust-explorer.exe") || lower.contains("rust-explorer")
}

/// Auto-heals the legacy v0.4.4 `HKCU\Software\Classes\Folder\shell\open` hijack that broke
/// Control Panel (`::{26EE0668-A00A-44D7-9371-BEB064C98683}`) and other virtual shell folders.
fn cleanup_legacy_folder_hijack() -> bool {
    let cmd_key = "Software\\Classes\\Folder\\shell\\open\\command";
    let default_cmd = read_hkcu_sz(cmd_key, None);
    let delegate = read_hkcu_sz(cmd_key, Some("DelegateExecute"));

    let is_winlite = default_cmd.as_deref().is_some_and(is_rustbar_explorer_cmd);
    let is_empty_delegate_broken =
        delegate.as_deref() == Some("") && default_cmd.as_deref().is_none_or(|s| s.trim().is_empty());

    if is_winlite || is_empty_delegate_broken {
        let open_w = to_wide("Software\\Classes\\Folder\\shell\\open");
        let deleted = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(open_w.as_ptr())).is_ok() };
        delete_empty_hkcu_key("Software\\Classes\\Folder\\shell");
        delete_empty_hkcu_key("Software\\Classes\\Folder");
        return deleted;
    }
    false
}

/// Ensures taskbar search, widgets, and default file explorer settings remain intact across
/// restarts and Windows Updates. Only writes values that have drifted; safe to call on a worker thread.
pub fn ensure_persistent_settings(keep_default_explorer: bool, custom_explorer: Option<&str>) {
    let mut tray_changed = false;
    let search_key = "Software\\Microsoft\\Windows\\CurrentVersion\\Search";
    tray_changed |= ensure_hkcu_dword(search_key, "SearchboxTaskbarMode", 0);
    tray_changed |= ensure_hkcu_dword(search_key, "SearchboxTaskbarModeCache", 0);
    tray_changed |= ensure_hkcu_dword(search_key, "IsDynamicSearchBoxEnabled", 0);
    let _ = ensure_hkcu_dword(search_key, "BingSearchEnabled", 0);
    let _ = ensure_hkcu_dword(search_key, "CortanaConsent", 0);
    tray_changed |= ensure_hkcu_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced",
        "TaskbarDa",
        0,
    );
    let _ = ensure_hkcu_dword(
        "Software\\Policies\\Microsoft\\Windows\\Explorer",
        "DisableSearchBoxSuggestions",
        1,
    );

    if tray_changed {
        let tray_w = to_wide("TraySettings");
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(tray_w.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                250,
                None,
            );
        }
    }

    // Always clean up legacy `Folder\shell\open` hijacks — never write to `Folder` again.
    let legacy_cleaned = cleanup_legacy_folder_hijack();
    let mut assoc_changed = legacy_cleaned;

    if keep_default_explorer {
        if let Some(exp) = custom_explorer {
            if Path::new(exp).is_file() {
                let dir_registered = read_hkcu_sz(
                    "Software\\Classes\\Directory\\shell\\open\\command",
                    None,
                )
                .as_deref()
                .is_some_and(is_rustbar_explorer_cmd);
                let drive_registered =
                    read_hkcu_sz("Software\\Classes\\Drive\\shell\\open\\command", None)
                        .as_deref()
                        .is_some_and(is_rustbar_explorer_cmd);

                // Only maintain `Directory` and `Drive` if the user already opted in (or is
                // migrating off the legacy `Folder` hijack). Portable/Scoop/restored users are
                // never silently hijacked.
                if legacy_cleaned || dir_registered || drive_registered {
                    let cmd = format!("\"{exp}\" \"%1\"");
                    assoc_changed |= ensure_hkcu_sz("Software\\Classes\\Directory\\shell", None, "open");
                    assoc_changed |= ensure_hkcu_sz(
                        "Software\\Classes\\Directory\\shell\\open\\command",
                        None,
                        &cmd,
                    );
                    assoc_changed |= delete_hkcu_value(
                        "Software\\Classes\\Directory\\shell\\open\\command",
                        "DelegateExecute",
                    );

                    assoc_changed |= ensure_hkcu_sz("Software\\Classes\\Drive\\shell", None, "open");
                    assoc_changed |= ensure_hkcu_sz(
                        "Software\\Classes\\Drive\\shell\\open\\command",
                        None,
                        &cmd,
                    );
                    assoc_changed |= delete_hkcu_value(
                        "Software\\Classes\\Drive\\shell\\open\\command",
                        "DelegateExecute",
                    );
                }
            }
        }
    }

    if assoc_changed {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
    }
}

pub fn copy_to_clipboard(hwnd: HWND, text: &str) {
    let wide = to_wide(text);
    let byte_len = wide.len() * size_of::<u16>();

    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        let _ = EmptyClipboard();

        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT_ID, HANDLE(hmem.0));
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn paste_from_clipboard(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let result = match GetClipboardData(CF_UNICODETEXT_ID) {
            Ok(handle) if !handle.is_invalid() => {
                let hglobal = HGLOBAL(handle.0);
                let ptr = GlobalLock(hglobal) as *const u16;
                if ptr.is_null() {
                    None
                } else {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let text = String::from_utf16_lossy(slice);
                    let _ = GlobalUnlock(hglobal);
                    Some(text)
                }
            }
            _ => None,
        };
        let _ = CloseClipboard();
        result
    }
}

pub fn run_power_action(hwnd: HWND, action: &str) {
    match action {
        "lock" => unsafe {
            let _ = LockWorkStation();
        },
        "sleep" => shell_execute(
            hwnd,
            "open",
            "rundll32.exe",
            Some("powrprof.dll,SetSuspendState 0,1,0"),
        ),
        "restart" => shell_execute(hwnd, "open", "shutdown.exe", Some("/r /t 0")),
        "shutdown" => shell_execute(hwnd, "open", "shutdown.exe", Some("/s /t 0")),
        _ => {}
    }
}

pub fn launch_entry_async(
    hwnd: HWND,
    entry: IndexEntry,
    open_containing_folder: bool,
    custom_explorer: Option<String>,
) {
    if entry.kind == EntryKind::Calc && !open_containing_folder {
        copy_to_clipboard(hwnd, &entry.launch_target);
        return;
    }
    if entry.kind == EntryKind::Clipboard {
        rustbar_start::clipboard::win::paste_clip_now(hwnd, &entry.launch_target);
        return;
    }
    if entry.kind == EntryKind::Window {
        rustbar_start::palette::win::activate_window(&entry.launch_target);
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        launch_entry(
            HWND(hwnd_raw as *mut _),
            &entry,
            open_containing_folder,
            custom_explorer.as_deref(),
        );
    });
}

/// Launches an app, file, shell command, system tool, or terminal elevated via `ShellExecuteW("runas")`.
pub fn launch_entry_elevated_async(_hwnd: HWND, entry: IndexEntry) {
    if !rustbar_start::model::can_run_as_admin(&entry) {
        return;
    }
    std::thread::spawn(move || {
        // Wait for RustBar Start and any popup menu to finish hiding before UAC captures the
        // Secure Desktop background, and pass NULL parent HWND so the prompt is desktop-owned.
        std::thread::sleep(std::time::Duration::from_millis(80));
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { CoUninitialize() };
                }
            }
        }
        let _com = ComGuard(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() });
        let hwnd = HWND::default();
        match entry.kind {
            EntryKind::App | EntryKind::File | EntryKind::Recent => {
                shell_execute(hwnd, "runas", &entry.launch_target, None);
            }
            EntryKind::Command => {
                if let Some(ps_cmd) = entry.launch_target.strip_prefix("ps:") {
                    let args = format!("-NoExit -Command \"{ps_cmd}\"");
                    shell_execute(hwnd, "runas", "powershell.exe", Some(&args));
                } else if let Some(cmdk) = entry.launch_target.strip_prefix("cmdk:") {
                    let args = format!("/K {cmdk}");
                    shell_execute(hwnd, "runas", "cmd.exe", Some(&args));
                } else if matches!(
                    entry.launch_target.as_str(),
                    "wt.exe" | "powershell.exe" | "cmd.exe"
                ) {
                    shell_execute(hwnd, "runas", &entry.launch_target, None);
                } else {
                    let args = format!("/C start \"\" {}", entry.launch_target);
                    shell_execute(hwnd, "runas", "cmd.exe", Some(&args));
                }
            }
            EntryKind::Action => {
                let target = entry.launch_target.trim();
                let low = target.to_ascii_lowercase();
                if low.starts_with("action:")
                    || low.starts_with("ms-settings:")
                    || low.starts_with("ms-screenclip:")
                    || low.is_empty()
                {
                    return;
                }
                if low.ends_with(".msc") {
                    shell_execute(hwnd, "runas", "mmc.exe", Some(target));
                } else if low.ends_with(".cpl") {
                    shell_execute(hwnd, "runas", "control.exe", Some(target));
                } else if let Some((exe, params)) = target.split_once(' ') {
                    shell_execute(hwnd, "runas", exe, Some(params));
                } else {
                    shell_execute(hwnd, "runas", target, None);
                }
            }
            EntryKind::UwpApp => {
                let low = entry.launch_target.to_ascii_lowercase();
                if low.contains("windowsterminal") || entry.name_lower.contains("terminal") {
                    shell_execute(hwnd, "runas", "wt.exe", None);
                } else if low.contains("powershell") || entry.name_lower.contains("powershell") {
                    let ps_exe = if Path::new("C:\\Program Files\\PowerShell\\7\\pwsh.exe").exists() {
                        "pwsh.exe"
                    } else {
                        "powershell.exe"
                    };
                    shell_execute(hwnd, "runas", ps_exe, None);
                }
            }
            _ => {}
        }
    });
}

pub fn launch_entry(
    hwnd: HWND,
    entry: &IndexEntry,
    open_containing_folder: bool,
    custom_explorer: Option<&str>,
) {
    if open_containing_folder
        && matches!(
            entry.kind,
            EntryKind::App | EntryKind::File | EntryKind::Dir | EntryKind::Recent
        )
    {
        let p = Path::new(&entry.launch_target);
        if p.exists() {
            if let Some(exp) = custom_explorer {
                let args = format!("--select \"{}\"", entry.launch_target);
                shell_execute(hwnd, "open", exp, Some(&args));
            } else {
                let args = format!("/select,\"{}\"", entry.launch_target);
                shell_execute(hwnd, "open", "explorer.exe", Some(&args));
            }
            return;
        }
    }

    match entry.kind {
        EntryKind::Calc => {
            copy_to_clipboard(hwnd, &entry.launch_target);
        }
        EntryKind::Dir => {
            if let Some(exp) = custom_explorer {
                let args = format!("\"{}\"", entry.launch_target);
                shell_execute(hwnd, "open", exp, Some(&args));
            } else {
                shell_execute(hwnd, "open", &entry.launch_target, None);
            }
        }
        EntryKind::UwpApp => {
            let target = format!("shell:AppsFolder\\{}", entry.launch_target);
            shell_execute(hwnd, "open", "explorer.exe", Some(&target));
        }
        EntryKind::Clipboard => {
            copy_to_clipboard(hwnd, &entry.launch_target);
        }
        EntryKind::Window => {
            rustbar_start::palette::win::activate_window(&entry.launch_target);
        }
        EntryKind::Command => {
            if let Some(ps_cmd) = entry.launch_target.strip_prefix("ps:") {
                let args = format!("-NoExit -Command \"{ps_cmd}\"");
                shell_execute(hwnd, "open", "powershell.exe", Some(&args));
            } else if let Some(cmdk) = entry.launch_target.strip_prefix("cmdk:") {
                let args = format!("/K {cmdk}");
                shell_execute(hwnd, "open", "cmd.exe", Some(&args));
            } else if matches!(
                entry.launch_target.as_str(),
                "wt.exe" | "powershell.exe" | "cmd.exe"
            ) {
                shell_execute(hwnd, "open", &entry.launch_target, None);
            } else {
                let args = format!("/C start \"\" {}", entry.launch_target);
                shell_execute(hwnd, "open", "cmd.exe", Some(&args));
            }
        }
        EntryKind::Action => match entry.launch_target.as_str() {
            "action:open-this-pc" => {
                if let Some(exp) = custom_explorer {
                    shell_execute(hwnd, "open", exp, None);
                } else {
                    shell_execute(hwnd, "open", "explorer.exe", None);
                }
            }
            "action:lock" => run_power_action(hwnd, "lock"),
            "action:sleep" => run_power_action(hwnd, "sleep"),
            "action:restart-explorer" => {
                shell_execute(
                    hwnd,
                    "open",
                    "cmd.exe",
                    Some("/C taskkill /f /im explorer.exe && start explorer.exe"),
                );
            }
            "action:open-config" => {
                let dir = Config::data_dir();
                let _ = std::fs::create_dir_all(&dir);
                let dir_str = dir.to_string_lossy().to_string();
                if let Some(exp) = custom_explorer {
                    let args = format!("\"{dir_str}\"");
                    shell_execute(hwnd, "open", exp, Some(&args));
                } else {
                    shell_execute(hwnd, "open", &dir_str, None);
                }
            }
            other => {
                if let Some((exe, params)) = other.split_once(' ') {
                    shell_execute(hwnd, "open", exe, Some(params));
                } else {
                    shell_execute(hwnd, "open", other, None);
                }
            }
        },
        EntryKind::App
        | EntryKind::File
        | EntryKind::Recent
        | EntryKind::Url
        | EntryKind::WebSearch => {
            shell_execute(hwnd, "open", &entry.launch_target, None);
        }
    }
}

pub fn shell_execute(hwnd: HWND, verb: &str, file: &str, params: Option<&str>) {
    let verb_w = to_wide(verb);
    let file_w = to_wide(file);
    let params_w = params.map(to_wide);
    let params_ptr = params_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());

    unsafe {
        ShellExecuteW(
            hwnd,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(file_w.as_ptr()),
            params_ptr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn is_startup_enabled() -> bool {
    let subkey = to_wide(RUN_SUBKEY);
    let val_name = to_wide(RUN_VALUE);
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let exists =
            RegQueryValueExW(hkey, PCWSTR(val_name.as_ptr()), None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_startup_enabled(enable: bool) -> Result<(), String> {
    let subkey = to_wide(RUN_SUBKEY);
    let val_name = to_wide(RUN_VALUE);

    unsafe {
        let mut hkey = zeroed();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("Failed to open HKCU Run key: {e}"))?;

        let res = if enable {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to locate executable: {e}"))?;
            let quoted = format!("\"{}\"", exe.to_string_lossy());
            let wide = to_wide(&quoted);
            let bytes = std::slice::from_raw_parts(
                wide.as_ptr() as *const u8,
                wide.len() * size_of::<u16>(),
            );
            RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("Failed to set startup entry: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        res
    }
}

pub fn parse_hotkey(spec: &str) -> (HOT_KEY_MODIFIERS, u32) {
    let mut mods = MOD_NOREPEAT;
    let mut vk: u32 = VK_SPACE.0 as u32;

    for part in spec.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            "space" => vk = VK_SPACE.0 as u32,
            s if s.len() == 1 => {
                let b = s.as_bytes()[0].to_ascii_uppercase();
                if b.is_ascii_alphanumeric() {
                    vk = b as u32;
                }
            }
            _ => {}
        }
    }

    if (mods & (MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN)).0 == 0 {
        mods |= MOD_ALT;
    }

    (mods, vk)
}

pub fn module_handle() -> windows::Win32::Foundation::HMODULE {
    unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() }
}

pub fn format_pwstr_buffer(buf: &mut [u16], text: &str) {
    let wide = to_wide(text);
    let count = wide.len().min(buf.len());
    if count > 0 {
        buf[..count - 1].copy_from_slice(&wide[..count - 1]);
        buf[count - 1] = 0;
    }
}
