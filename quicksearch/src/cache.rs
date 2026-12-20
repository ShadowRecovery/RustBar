use crate::config::{current_unix_secs, Config};
use crate::model::{EntryKind, IndexEntry};
use crate::search::SearchIndex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const CACHE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedEntry {
    name: String,
    subtitle: String,
    launch_target: String,
    kind: EntryKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IndexCacheFile {
    version: u32,
    saved_at: u64,
    entries: Vec<CachedEntry>,
}

/// Loads persisted index entries from `path`, returning `None` if missing, corrupt, or incompatible.
pub fn load_cache_from_path(path: &Path) -> Option<Vec<IndexEntry>> {
    let raw = fs::read_to_string(path).ok()?;
    let parsed: IndexCacheFile = serde_json::from_str(&raw).ok()?;
    if parsed.version != CACHE_VERSION {
        return None;
    }
    Some(
        parsed
            .entries
            .into_iter()
            .map(|c| IndexEntry::new(c.name, c.subtitle, c.launch_target, c.kind))
            .collect(),
    )
}

/// Atomically persists `entries` to `path` as JSON.
pub fn save_cache_to_path(path: &Path, entries: &[IndexEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create cache dir failed: {e}"))?;
    }
    let payload = IndexCacheFile {
        version: CACHE_VERSION,
        saved_at: current_unix_secs(),
        entries: entries
            .iter()
            .map(|e| CachedEntry {
                name: e.name.clone(),
                subtitle: e.subtitle.clone(),
                launch_target: e.launch_target.clone(),
                kind: e.kind,
            })
            .collect(),
    };
    let json = serde_json::to_string(&payload).map_err(|e| format!("serialize cache failed: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json.as_bytes()).map_err(|e| format!("write temp cache failed: {e}"))?;
    if fs::rename(&tmp_path, path).is_err() {
        fs::write(path, json.as_bytes()).map_err(|e| format!("write cache failed: {e}"))?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

pub fn load_default_cache() -> Option<Vec<IndexEntry>> {
    load_cache_from_path(&Config::index_cache_path())
}

pub fn save_default_cache(entries: &[IndexEntry]) -> Result<(), String> {
    save_cache_to_path(&Config::index_cache_path(), entries)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsChangeKind {
    Upsert,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedChange {
    Upsert(IndexEntry),
    Remove(String),
}

/// Returns `true` if `path` contains an ignored directory or junk filename.
pub fn should_ignore_path(path: &Path, ignore_dirs: &[String]) -> bool {
    let ignore_set: HashSet<String> = ignore_dirs.iter().map(|s| s.to_ascii_lowercase()).collect();
    for comp in path.components() {
        if let std::path::Component::Normal(os) = comp {
            let name = os.to_string_lossy();
            let lower = name.to_ascii_lowercase();
            if name.starts_with('.')
                || lower == "desktop.ini"
                || lower == "thumbs.db"
                || ignore_set.contains(&lower)
            {
                return true;
            }
        }
    }
    false
}

/// Performs filesystem metadata inspection OUTSIDE any index lock.
pub fn resolve_fs_changes(
    changes: &[(PathBuf, FsChangeKind)],
    ignore_dirs: &[String],
) -> Vec<ResolvedChange> {
    let mut out = Vec::with_capacity(changes.len());
    let mut seen = HashSet::new();

    // Process in reverse order so the latest event for a given path wins
    for (path, kind) in changes.iter().rev() {
        let key = path.to_string_lossy().to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if should_ignore_path(path, ignore_dirs) {
            continue;
        }
        let full = path.to_string_lossy().to_string();
        match kind {
            FsChangeKind::Remove => out.push(ResolvedChange::Remove(full)),
            FsChangeKind::Upsert => match fs::symlink_metadata(path) {
                Ok(meta) if meta.file_type().is_symlink() => {}
                Ok(meta) if meta.is_dir() => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&full)
                        .to_string();
                    out.push(ResolvedChange::Upsert(IndexEntry::new(
                        name,
                        full.clone(),
                        full,
                        EntryKind::Dir,
                    )));
                }
                Ok(meta) if meta.is_file() => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&full)
                        .to_string();
                    out.push(ResolvedChange::Upsert(IndexEntry::new(
                        name,
                        full.clone(),
                        full,
                        EntryKind::File,
                    )));
                }
                _ => out.push(ResolvedChange::Remove(full)),
            },
        }
    }
    out.reverse();
    out
}

/// Applies pre-resolved filesystem changes to `SearchIndex` in memory (no IO).
pub fn apply_resolved_changes(index: &mut SearchIndex, resolved: &[ResolvedChange]) -> usize {
    let mut changed = 0usize;
    for item in resolved {
        match item {
            ResolvedChange::Upsert(entry) => {
                index.upsert_entry(entry.clone());
                changed += 1;
            }
            ResolvedChange::Remove(path) => {
                changed += index.remove_path(path);
            }
        }
    }
    changed
}

#[cfg(windows)]
pub mod win {
    use super::{
        apply_resolved_changes, resolve_fs_changes, save_default_cache, should_ignore_path,
        FsChangeKind,
    };
    use crate::config::Config;
    use crate::model::{EntryKind, IndexEntry};
    use crate::search::SearchIndex;
    use parking_lot::Mutex;
    use std::collections::{HashMap, HashSet};
    use std::ffi::{c_void, OsStr};
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_HANDLE_EOF, ERROR_IO_PENDING, ERROR_MORE_DATA,
        ERROR_NOTIFY_ENUM_DIR, GENERIC_READ, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED,
        FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME,
        FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
        FILE_FLAGS_AND_ATTRIBUTES, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME,
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_INFORMATION,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, MFT_ENUM_DATA_V0, USN_JOURNAL_DATA_V0,
        USN_RECORD_V2,
    };
    use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
    use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() && !self.0 .0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide_local(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    /// Attempts fast NTFS USN/MFT enumeration for `roots` when running elevated.
    /// Returns `None` gracefully on non-admin access denied, non-NTFS volumes, or disabled USN journal.
    pub fn try_enumerate_usn_roots(
        roots: &[PathBuf],
        ignore_dirs: &[String],
        max_files: usize,
    ) -> Option<Vec<IndexEntry>> {
        if roots.is_empty() || max_files == 0 {
            return None;
        }

        let mut by_drive: HashMap<char, Vec<PathBuf>> = HashMap::new();
        for r in roots {
            let s = r.to_string_lossy();
            let b = s.as_bytes();
            if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
                let drv = (b[0] as char).to_ascii_uppercase();
                by_drive.entry(drv).or_default().push(r.clone());
            } else {
                return None;
            }
        }

        let mut out = Vec::new();
        for (drive, drive_roots) in by_drive {
            let volume_entries = enumerate_usn_drive(drive, &drive_roots, ignore_dirs, max_files - out.len())?;
            out.extend(volume_entries);
            if out.len() >= max_files {
                out.truncate(max_files);
                break;
            }
        }
        Some(out)
    }

    struct FrnNode {
        parent_frn: u64,
        name: String,
        is_dir: bool,
    }

    fn enumerate_usn_drive(
        drive: char,
        roots: &[PathBuf],
        ignore_dirs: &[String],
        max_files: usize,
    ) -> Option<Vec<IndexEntry>> {
        let vol_path = format!("\\\\.\\{drive}:");
        let vol_w = to_wide_local(&vol_path);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(vol_w.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
            .ok()?
        };
        let _guard = HandleGuard(handle);

        let mut journal: USN_JOURNAL_DATA_V0 = unsafe { zeroed() };
        let mut bytes_ret = 0u32;
        let q_ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some(&mut journal as *mut _ as *mut c_void),
                size_of::<USN_JOURNAL_DATA_V0>() as u32,
                Some(&mut bytes_ret),
                None,
            )
        };
        if q_ok.is_err() {
            return None;
        }

        let mut enum_data = MFT_ENUM_DATA_V0 {
            StartFileReferenceNumber: 0,
            LowUsn: 0,
            HighUsn: journal.NextUsn,
        };
        let mut buf = vec![0u8; 64 * 1024];
        let mut nodes: HashMap<u64, FrnNode> = HashMap::with_capacity(32_768);

        loop {
            let mut out_bytes = 0u32;
            let res = unsafe {
                DeviceIoControl(
                    handle,
                    FSCTL_ENUM_USN_DATA,
                    Some(&enum_data as *const _ as *const c_void),
                    size_of::<MFT_ENUM_DATA_V0>() as u32,
                    Some(buf.as_mut_ptr() as *mut c_void),
                    buf.len() as u32,
                    Some(&mut out_bytes),
                    None,
                )
            };
            if let Err(err) = res {
                let code = err.code().0 as u32 & 0xFFFF;
                if code == ERROR_HANDLE_EOF.0 || code == ERROR_MORE_DATA.0 && out_bytes <= 8 {
                    break;
                }
                if code != ERROR_MORE_DATA.0 {
                    if nodes.is_empty() {
                        return None;
                    }
                    break;
                }
            }
            if out_bytes <= 8 {
                break;
            }

            let next_frn = u64::from_le_bytes(buf[..8].try_into().ok()?);
            enum_data.StartFileReferenceNumber = next_frn;

            let mut offset = 8usize;
            while offset + size_of::<USN_RECORD_V2>() <= out_bytes as usize {
                let rec_ptr = unsafe { buf.as_ptr().add(offset) as *const USN_RECORD_V2 };
                let rec = unsafe { std::ptr::read_unaligned(rec_ptr) };
                if rec.RecordLength == 0 || offset + rec.RecordLength as usize > out_bytes as usize {
                    break;
                }
                if rec.MajorVersion == 2 {
                    let name_off = offset + rec.FileNameOffset as usize;
                    let name_bytes = rec.FileNameLength as usize;
                    if name_off + name_bytes <= offset + rec.RecordLength as usize && name_bytes >= 2 {
                        let u16_len = name_bytes / 2;
                        let mut u16_buf = Vec::with_capacity(u16_len);
                        for idx in 0..u16_len {
                            let lo = buf[name_off + idx * 2];
                            let hi = buf[name_off + idx * 2 + 1];
                            u16_buf.push(u16::from_le_bytes([lo, hi]));
                        }
                        let name = String::from_utf16_lossy(&u16_buf);
                        let is_dir = (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                        nodes.insert(
                            rec.FileReferenceNumber,
                            FrnNode {
                                parent_frn: rec.ParentFileReferenceNumber,
                                name,
                                is_dir,
                            },
                        );
                    }
                }
                offset += rec.RecordLength as usize;
            }
        }

        let root_lowers: Vec<String> = roots
            .iter()
            .map(|r| {
                r.to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_ascii_lowercase()
            })
            .collect();
        let ignore_set: HashSet<String> =
            ignore_dirs.iter().map(|s| s.to_ascii_lowercase()).collect();

        let drive_prefix = format!("{drive}:");
        let mut out = Vec::new();
        let mut path_cache: HashMap<u64, String> = HashMap::new();

        for (&frn, node) in &nodes {
            if out.len() >= max_files {
                break;
            }
            if node.name.starts_with('.')
                || node.name.eq_ignore_ascii_case("desktop.ini")
                || node.name.eq_ignore_ascii_case("thumbs.db")
            {
                continue;
            }
            if node.is_dir && ignore_set.contains(&node.name.to_ascii_lowercase()) {
                continue;
            }
            let Some(full_path) =
                resolve_frn_path(frn, &drive_prefix, &nodes, &mut path_cache, 0)
            else {
                continue;
            };
            let full_low = full_path.to_ascii_lowercase();
            if !root_lowers.iter().any(|r| {
                full_low.starts_with(r)
                    && full_low
                        .as_bytes()
                        .get(r.len())
                        .map(|&b| b == b'\\' || b == b'/')
                        .unwrap_or(false)
            }) {
                continue;
            }
            if should_ignore_path(Path::new(&full_path), ignore_dirs) {
                continue;
            }
            let kind = if node.is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
            out.push(IndexEntry::new(
                node.name.clone(),
                full_path.clone(),
                full_path,
                kind,
            ));
        }
        Some(out)
    }

    fn resolve_frn_path(
        frn: u64,
        drive_prefix: &str,
        nodes: &HashMap<u64, FrnNode>,
        cache: &mut HashMap<u64, String>,
        depth: usize,
    ) -> Option<String> {
        if depth > 48 {
            return None;
        }
        if let Some(cached) = cache.get(&frn) {
            return Some(cached.clone());
        }
        let node = nodes.get(&frn)?;
        let full = if node.parent_frn == frn || !nodes.contains_key(&node.parent_frn) {
            format!("{drive_prefix}\\{}", node.name)
        } else {
            let parent = resolve_frn_path(node.parent_frn, drive_prefix, nodes, cache, depth + 1)?;
            format!("{parent}\\{}", node.name)
        };
        cache.insert(frn, full.clone());
        Some(full)
    }

    /// Background `ReadDirectoryChangesW` watchers on indexed user roots.
    pub struct RootWatcherGroup {
        stop_flag: Arc<AtomicBool>,
        stop_event_raw: isize,
        threads: Vec<JoinHandle<()>>,
    }

    impl RootWatcherGroup {
        pub fn start(
            hwnd: HWND,
            notify_msg: u32,
            reindex_msg: u32,
            config: Config,
            index: Arc<Mutex<SearchIndex>>,
        ) -> Self {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let stop_event = unsafe { CreateEventW(None, true, false, None).unwrap_or_default() };
            let stop_event_raw = stop_event.0 as isize;
            let hwnd_raw = hwnd.0 as isize;

            let mut threads = Vec::new();
            for root in config.resolved_roots() {
                let sf = Arc::clone(&stop_flag);
                let idx = Arc::clone(&index);
                let ignore_dirs = config.ignore_dirs.clone();
                let handle = std::thread::spawn(move || {
                    watch_root_loop(
                        root,
                        ignore_dirs,
                        idx,
                        hwnd_raw,
                        notify_msg,
                        reindex_msg,
                        sf,
                        stop_event_raw,
                    );
                });
                threads.push(handle);
            }

            let mut start_menu_dirs = Vec::new();
            if let Ok(program_data) = std::env::var("ProgramData") {
                let p = PathBuf::from(program_data).join("Microsoft\\Windows\\Start Menu\\Programs");
                if p.is_dir() {
                    start_menu_dirs.push(p);
                }
            }
            if let Ok(app_data) = std::env::var("APPDATA") {
                let p = PathBuf::from(app_data).join("Microsoft\\Windows\\Start Menu\\Programs");
                if p.is_dir() {
                    start_menu_dirs.push(p);
                }
            }
            for sm_dir in start_menu_dirs {
                let sf = Arc::clone(&stop_flag);
                let handle = std::thread::spawn(move || {
                    watch_start_menu_loop(sm_dir, hwnd_raw, reindex_msg, sf, stop_event_raw);
                });
                threads.push(handle);
            }

            Self {
                stop_flag,
                stop_event_raw,
                threads,
            }
        }

        pub fn stop(&mut self) {
            self.stop_flag.store(true, Ordering::SeqCst);
            if self.stop_event_raw != 0 {
                unsafe {
                    let _ = SetEvent(HANDLE(self.stop_event_raw as *mut c_void));
                }
            }
            for t in self.threads.drain(..) {
                let _ = t.join();
            }
            if self.stop_event_raw != 0 {
                unsafe {
                    let _ = CloseHandle(HANDLE(self.stop_event_raw as *mut c_void));
                }
                self.stop_event_raw = 0;
            }
        }
    }

    impl Drop for RootWatcherGroup {
        fn drop(&mut self) {
            self.stop();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn watch_root_loop(
        root: PathBuf,
        ignore_dirs: Vec<String>,
        index: Arc<Mutex<SearchIndex>>,
        hwnd_raw: isize,
        notify_msg: u32,
        reindex_msg: u32,
        stop_flag: Arc<AtomicBool>,
        stop_event_raw: isize,
    ) {
        let root_w = to_wide_local(&root.to_string_lossy());
        let dir_handle = unsafe {
            CreateFileW(
                PCWSTR(root_w.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        let Ok(dir_handle) = dir_handle else {
            return;
        };
        let _dir_guard = HandleGuard(dir_handle);

        let Ok(io_event) = (unsafe { CreateEventW(None, true, false, None) }) else {
            return;
        };
        let _io_guard = HandleGuard(io_event);

        let stop_event = HANDLE(stop_event_raw as *mut c_void);
        let mut buf = vec![0u8; 32 * 1024];
        let mut last_cache_save = Instant::now();

        while !stop_flag.load(Ordering::Relaxed) {
            let mut overlapped: OVERLAPPED = unsafe { zeroed() };
            overlapped.hEvent = io_event;

            let issued = unsafe {
                ReadDirectoryChangesW(
                    dir_handle,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    true,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_LAST_WRITE,
                    None,
                    Some(&mut overlapped),
                    None,
                )
            };
            if let Err(err) = issued {
                let code = unsafe { GetLastError() };
                if code != ERROR_IO_PENDING && (err.code().0 as u32 & 0xFFFF) != ERROR_IO_PENDING.0 {
                    break;
                }
            }

            let handles = [stop_event, io_event];
            let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            if wait == WAIT_OBJECT_0 || stop_flag.load(Ordering::Relaxed) {
                unsafe {
                    let _ = CancelIoEx(dir_handle, Some(&overlapped));
                }
                break;
            }

            let mut bytes_ret = 0u32;
            let ov_res = unsafe { GetOverlappedResult(dir_handle, &overlapped, &mut bytes_ret, false) };
            if let Err(err) = ov_res {
                let code = err.code().0 as u32 & 0xFFFF;
                if code == ERROR_NOTIFY_ENUM_DIR.0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut c_void),
                            reindex_msg,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                break;
            }

            if bytes_ret == 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut c_void),
                        reindex_msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }

            let changes = parse_notify_buffer(&root, &buf[..bytes_ret as usize]);
            if !changes.is_empty() {
                // Coalesce burst writes briefly
                std::thread::sleep(Duration::from_millis(120));
                let resolved = resolve_fs_changes(&changes, &ignore_dirs);
                if !resolved.is_empty() {
                    let delta_count = {
                        let mut idx = index.lock();
                        apply_resolved_changes(&mut idx, &resolved)
                    };
                    if delta_count > 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut c_void),
                                notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        if last_cache_save.elapsed() >= Duration::from_secs(15) {
                            let snapshot = {
                                let idx = index.lock();
                                idx.entries_slice().to_vec()
                            };
                            let _ = save_default_cache(&snapshot);
                            last_cache_save = Instant::now();
                        }
                    }
                }
            }
        }
    }

    fn watch_start_menu_loop(
        dir: PathBuf,
        hwnd_raw: isize,
        reindex_msg: u32,
        stop_flag: Arc<AtomicBool>,
        stop_event_raw: isize,
    ) {
        let dir_w = to_wide_local(&dir.to_string_lossy());
        let dir_handle = unsafe {
            CreateFileW(
                PCWSTR(dir_w.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        let Ok(dir_handle) = dir_handle else {
            return;
        };
        let _dir_guard = HandleGuard(dir_handle);

        let Ok(io_event) = (unsafe { CreateEventW(None, true, false, None) }) else {
            return;
        };
        let _io_guard = HandleGuard(io_event);

        let stop_event = HANDLE(stop_event_raw as *mut c_void);
        let mut buf = vec![0u8; 16 * 1024];
        let mut last_trigger: Option<Instant> = None;

        while !stop_flag.load(Ordering::Relaxed) {
            let mut overlapped: OVERLAPPED = unsafe { zeroed() };
            overlapped.hEvent = io_event;

            let issued = unsafe {
                ReadDirectoryChangesW(
                    dir_handle,
                    buf.as_mut_ptr() as *mut c_void,
                    buf.len() as u32,
                    true,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                    None,
                    Some(&mut overlapped),
                    None,
                )
            };
            if let Err(err) = issued {
                let code = unsafe { GetLastError() };
                if code != ERROR_IO_PENDING && (err.code().0 as u32 & 0xFFFF) != ERROR_IO_PENDING.0 {
                    break;
                }
            }

            let handles = [stop_event, io_event];
            let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            if wait == WAIT_OBJECT_0 || stop_flag.load(Ordering::Relaxed) {
                unsafe {
                    let _ = CancelIoEx(dir_handle, Some(&overlapped));
                }
                break;
            }

            let mut bytes_ret = 0u32;
            let ov_res = unsafe { GetOverlappedResult(dir_handle, &overlapped, &mut bytes_ret, false) };
            if ov_res.is_err() {
                continue;
            }

            // Debounce installer bursts before requesting a background reindex.
            std::thread::sleep(Duration::from_millis(1500));
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            if last_trigger
                .map(|t| t.elapsed() < Duration::from_secs(3))
                .unwrap_or(false)
            {
                continue;
            }
            last_trigger = Some(Instant::now());
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut c_void),
                    reindex_msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn parse_notify_buffer(root: &Path, buf: &[u8]) -> Vec<(PathBuf, FsChangeKind)> {
        let mut out = Vec::new();
        let mut offset = 0usize;
        while offset + size_of::<FILE_NOTIFY_INFORMATION>() <= buf.len() {
            let ptr = unsafe { buf.as_ptr().add(offset) as *const FILE_NOTIFY_INFORMATION };
            let info = unsafe { std::ptr::read_unaligned(ptr) };
            let name_bytes = info.FileNameLength as usize;
            let name_off = offset + 12; // offsetof(FILE_NOTIFY_INFORMATION, FileName)
            if name_off + name_bytes <= buf.len() && name_bytes >= 2 {
                let u16_len = name_bytes / 2;
                let mut u16_buf = Vec::with_capacity(u16_len);
                for i in 0..u16_len {
                    u16_buf.push(u16::from_le_bytes([
                        buf[name_off + i * 2],
                        buf[name_off + i * 2 + 1],
                    ]));
                }
                let rel = String::from_utf16_lossy(&u16_buf);
                let full = root.join(rel);
                let kind = match info.Action {
                    FILE_ACTION_REMOVED | FILE_ACTION_RENAMED_OLD_NAME => FsChangeKind::Remove,
                    FILE_ACTION_ADDED | FILE_ACTION_MODIFIED | FILE_ACTION_RENAMED_NEW_NAME => {
                        FsChangeKind::Upsert
                    }
                    _ => FsChangeKind::Upsert,
                };
                out.push((full, kind));
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            offset += info.NextEntryOffset as usize;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn index_cache_round_trips_cleanly() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "quicksearch-cache-test-{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&tmp_dir);
        let cache_path = tmp_dir.join("index_cache.json");

        let entries = vec![
            IndexEntry::new("Notepad", "C:\\Windows\\notepad.exe", "notepad.exe", EntryKind::App),
            IndexEntry::new(
                "Display Settings",
                "Resolution & scaling",
                "ms-settings:display",
                EntryKind::Action,
            ),
            IndexEntry::new(
                "notes.txt",
                "C:\\Users\\user\\Documents\\notes.txt",
                "C:\\Users\\user\\Documents\\notes.txt",
                EntryKind::File,
            ),
        ];

        save_cache_to_path(&cache_path, &entries).expect("save cache");
        let loaded = load_cache_from_path(&cache_path).expect("load cache");
        assert_eq!(loaded, entries);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn resolve_and_apply_fs_changes_incrementally() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "quicksearch-fs-delta-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(tmp_dir.join("sub")).unwrap();
        let file_a = tmp_dir.join("sub").join("alpha.txt");
        fs::write(&file_a, b"hello").unwrap();
        let ignored_file = tmp_dir.join("node_modules").join("pkg.js");

        let mut index = SearchIndex::new(Vec::new(), HashMap::new());
        let ignore = vec!["node_modules".to_string(), ".git".to_string()];

        let resolved = resolve_fs_changes(
            &[
                (file_a.clone(), FsChangeKind::Upsert),
                (ignored_file, FsChangeKind::Upsert),
            ],
            &ignore,
        );
        assert_eq!(resolved.len(), 1);
        assert_eq!(apply_resolved_changes(&mut index, &resolved), 1);
        assert_eq!(index.len(), 1);
        assert_eq!(index.entries_slice()[0].name, "alpha.txt");

        // Removing the file deletes it from the index
        fs::remove_file(&file_a).unwrap();
        let resolved_rm = resolve_fs_changes(&[(file_a, FsChangeKind::Remove)], &ignore);
        assert_eq!(apply_resolved_changes(&mut index, &resolved_rm), 1);
        assert!(index.is_empty());

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
