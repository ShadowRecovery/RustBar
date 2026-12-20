use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use win_lite_core::guardian::{resume_pid, snapshot_processes, suspend_and_trim_pid, terminate_pid};

static SUSPENDED_PIDS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

/// Suspends `SearchHost.exe` (and optionally `StartMenuExperienceHost.exe`), terminates
/// `SearchHost.exe`'s `msedgewebview2.exe` child tree, and trims their working sets to reclaim RAM
/// without triggering Windows' automatic process respawn.
pub fn enforce(freeze_start_menu: bool) -> (usize, usize) {
    let procs = snapshot_processes();
    let mut parent_map: HashMap<u32, u32> = HashMap::with_capacity(procs.len());
    let mut search_pids: HashSet<u32> = HashSet::new();
    let mut start_pids: HashSet<u32> = HashSet::new();

    for p in &procs {
        parent_map.insert(p.pid, p.parent_pid);
        if p.exe_lower == "searchhost.exe" {
            search_pids.insert(p.pid);
        } else if freeze_start_menu && p.exe_lower == "startmenuexperiencehost.exe" {
            start_pids.insert(p.pid);
        }
    }

    let mut suspended_count = 0usize;
    let mut killed_webview_count = 0usize;

    let mut tracked_guard = SUSPENDED_PIDS.lock();
    let tracked = tracked_guard.get_or_insert_with(HashSet::new);

    // 1. Freeze SearchHost.exe & StartMenuExperienceHost.exe BEFORE terminating WebView2 children
    //    so they cannot immediately respawn child renderers.
    for pid in search_pids.iter().chain(start_pids.iter()).copied() {
        if suspend_and_trim_pid(pid) {
            tracked.insert(pid);
            suspended_count += 1;
        }
    }

    // 2. Kill every msedgewebview2.exe whose ancestor chain includes SearchHost.exe
    if !search_pids.is_empty() {
        for p in &procs {
            if p.exe_lower != "msedgewebview2.exe" {
                continue;
            }
            if is_descendant_of(p.pid, &search_pids, &parent_map) && terminate_pid(p.pid) {
                killed_webview_count += 1;
            }
        }
    }

    (suspended_count, killed_webview_count)
}

/// Resumes any suspended `SearchHost.exe` / `StartMenuExperienceHost.exe` processes cleanly.
pub fn resume_all() {
    let procs = snapshot_processes();
    let mut target_pids: HashSet<u32> = {
        let mut guard = SUSPENDED_PIDS.lock();
        guard.take().unwrap_or_default()
    };
    for p in procs {
        if p.exe_lower == "searchhost.exe" || p.exe_lower == "startmenuexperiencehost.exe" {
            target_pids.insert(p.pid);
        }
    }

    for pid in target_pids {
        let _ = resume_pid(pid);
    }
}

fn is_descendant_of(
    mut pid: u32,
    roots: &HashSet<u32>,
    parent_map: &HashMap<u32, u32>,
) -> bool {
    for _ in 0..8 {
        let Some(&ppid) = parent_map.get(&pid) else {
            return false;
        };
        if ppid == 0 || ppid == pid {
            return false;
        }
        if roots.contains(&ppid) {
            return true;
        }
        pid = ppid;
    }
    false
}
