use crate::model::{EntryKind, IndexEntry, SearchResult};
use crate::search::score_match_with_spans;
use std::collections::VecDeque;

pub const MAX_CLIPBOARD_HISTORY: usize = 30;
pub const MAX_CLIP_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipItem {
    pub text: String,
    pub preview_title: String,
    pub captured_at: u64,
    pub pinned: bool,
}

/// Bounded in-memory clipboard history ring buffer (newest at index 0).
#[derive(Debug)]
pub struct ClipboardHistory {
    items: VecDeque<ClipItem>,
    max_items: usize,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::new(MAX_CLIPBOARD_HISTORY)
    }
}

impl ClipboardHistory {
    pub fn new(max_items: usize) -> Self {
        Self {
            items: VecDeque::with_capacity(max_items.max(1)),
            max_items: max_items.max(1),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.retain(|c| c.pinned);
    }

    pub fn items(&self) -> &VecDeque<ClipItem> {
        &self.items
    }

    pub fn is_pinned(&self, text: &str) -> bool {
        self.items.iter().any(|c| c.text == text && c.pinned)
    }

    pub fn pinned_texts(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|c| c.pinned)
            .map(|c| c.text.clone())
            .collect()
    }

    /// Loads persisted pinned clips into history, preserving order and marking existing matches pinned.
    pub fn load_pinned_texts(&mut self, texts: Vec<String>) {
        for text in texts.into_iter().rev() {
            if text.trim().is_empty() || text.len() > MAX_CLIP_BYTES {
                continue;
            }
            if let Some(pos) = self.items.iter().position(|c| c.text == text) {
                if let Some(mut existing) = self.items.remove(pos) {
                    existing.pinned = true;
                    self.items.push_front(existing);
                }
            } else {
                let preview_title = make_preview_title(&text);
                self.items.push_front(ClipItem {
                    text,
                    preview_title,
                    captured_at: 0,
                    pinned: true,
                });
            }
        }
        self.evict_excess();
    }

    /// Toggles the pinned flag for `text`. Returns the new pinned state if the item exists.
    pub fn toggle_pin(&mut self, text: &str) -> Option<bool> {
        let item = self.items.iter_mut().find(|c| c.text == text)?;
        item.pinned = !item.pinned;
        Some(item.pinned)
    }

    /// Removes the clip matching `text`. Returns `true` if removed.
    pub fn remove(&mut self, text: &str) -> bool {
        if let Some(pos) = self.items.iter().position(|c| c.text == text) {
            self.items.remove(pos);
            return true;
        }
        false
    }

    fn evict_excess(&mut self) {
        while self.items.len() > self.max_items {
            if let Some(pos) = self.items.iter().rposition(|c| !c.pinned) {
                self.items.remove(pos);
            } else {
                break;
            }
        }
    }

    /// Pushes a text clip to the front, deduplicating existing identical entries and enforcing capacity.
    /// Returns `true` if the history changed.
    pub fn push(&mut self, text: String, captured_at: u64) -> bool {
        if text.trim().is_empty() || text.len() > MAX_CLIP_BYTES {
            return false;
        }
        if self.items.front().map(|f| f.text == text).unwrap_or(false) {
            return false;
        }
        let was_pinned = if let Some(pos) = self.items.iter().position(|c| c.text == text) {
            self.items.remove(pos).map(|c| c.pinned).unwrap_or(false)
        } else {
            false
        };
        let preview_title = make_preview_title(&text);
        self.items.push_front(ClipItem {
            text,
            preview_title,
            captured_at,
            pinned: was_pinned,
        });
        self.evict_excess();
        true
    }

    fn format_subtitle(item: &ClipItem) -> String {
        let chars = item.text.chars().count();
        if item.pinned {
            format!("Pinned • Enter paste • Ctrl+P unpin • Del remove ({chars} chars)")
        } else {
            format!("Enter paste • Ctrl+P pin • Del remove ({chars} chars)")
        }
    }

    /// Queries clipboard history entries, returning pinned items first and newest-first within each group.
    pub fn query(&self, filter: &str, max_results: usize) -> Vec<SearchResult> {
        let max_results = max_results.max(1);
        let q = filter.trim().to_lowercase();
        let mut out = Vec::new();

        if q.is_empty() {
            let mut order: Vec<(bool, usize)> = self
                .items
                .iter()
                .enumerate()
                .map(|(idx, item)| (!item.pinned, idx))
                .collect();
            order.sort_unstable();
            for (rank, (_, idx)) in order.into_iter().take(max_results).enumerate() {
                let item = &self.items[idx];
                out.push(SearchResult {
                    entry: IndexEntry::new(
                        item.preview_title.clone(),
                        Self::format_subtitle(item),
                        item.text.clone(),
                        EntryKind::Clipboard,
                    ),
                    score: 9_000 - rank as i32,
                    match_indices: Vec::new(),
                });
            }
            return out;
        }

        let mut scored: Vec<(bool, i32, usize, Vec<usize>)> = Vec::new();
        for (idx, item) in self.items.iter().enumerate() {
            let text_low = item.text.to_lowercase();
            if let Some((s, spans)) = score_match_with_spans(&q, &item.preview_title, &text_low) {
                // Slight recency tie-breaker for newer clips
                let recency_bias = (self.max_items.saturating_sub(idx)) as i32;
                scored.push((item.pinned, s + recency_bias, idx, spans));
            }
        }
        scored.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });

        for (_, score, idx, match_indices) in scored.into_iter().take(max_results) {
            let item = &self.items[idx];
            out.push(SearchResult {
                entry: IndexEntry::new(
                    item.preview_title.clone(),
                    Self::format_subtitle(item),
                    item.text.clone(),
                    EntryKind::Clipboard,
                ),
                score,
                match_indices,
            });
        }
        out
    }
}

fn make_preview_title(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len().min(120));
    let mut prev_space = true;
    for ch in text.chars() {
        let mapped = if ch.is_control() || ch.is_whitespace() {
            ' '
        } else {
            ch
        };
        if mapped == ' ' {
            if !prev_space {
                collapsed.push(' ');
            }
            prev_space = true;
        } else {
            collapsed.push(mapped);
            prev_space = false;
        }
        if collapsed.chars().count() >= 96 {
            break;
        }
    }
    let trimmed = collapsed.trim().to_string();
    if text.chars().count() > 96 && !trimmed.ends_with("...") {
        format!("{trimmed}...")
    } else {
        trimmed
    }
}

#[cfg(windows)]
pub mod win {
    use std::ffi::OsStr;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::copy_nonoverlapping;
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::DataExchange::{
        AddClipboardFormatListener, CloseClipboard, EmptyClipboard, OpenClipboard,
        RemoveClipboardFormatListener, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_CONTROL,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    const CF_UNICODETEXT_ID: u32 = 13;

    pub fn register_clipboard_listener(hwnd: HWND) -> bool {
        unsafe { AddClipboardFormatListener(hwnd).is_ok() }
    }

    pub fn unregister_clipboard_listener(hwnd: HWND) {
        unsafe {
            let _ = RemoveClipboardFormatListener(hwnd);
        }
    }

    fn set_clipboard_text(hwnd: HWND, text: &str) {
        let wide: Vec<u16> = OsStr::new(text).encode_wide().chain(Some(0)).collect();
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

    /// Copies `text` to the Windows clipboard and sends `Ctrl+V` after a short delay
    /// so the previously focused application receives the paste.
    pub fn paste_clip_now(hwnd: HWND, text: &str) {
        set_clipboard_text(hwnd, text);
        let self_raw = hwnd.0 as isize;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(45));
            unsafe {
                let fg = GetForegroundWindow();
                if fg.0 as isize == self_raw {
                    return;
                }
                let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: 0,
                            dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                let inputs = [
                    make_key(VK_CONTROL, false),
                    make_key(VIRTUAL_KEY(b'V' as u16), false),
                    make_key(VIRTUAL_KEY(b'V' as u16), true),
                    make_key(VK_CONTROL, true),
                ];
                let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_caps_at_max_and_deduplicates() {
        let mut hist = ClipboardHistory::new(30);
        assert!(!hist.push("   \n\t ".into(), 1));
        assert!(hist.is_empty());

        for i in 1..=35 {
            assert!(hist.push(format!("clip-{i}"), i as u64));
        }
        assert_eq!(hist.len(), 30);
        assert_eq!(hist.items()[0].text, "clip-35");
        assert_eq!(hist.items()[29].text, "clip-6");

        // Re-pushing an existing item moves it to front without increasing size
        assert!(hist.push("clip-10".into(), 100));
        assert_eq!(hist.len(), 30);
        assert_eq!(hist.items()[0].text, "clip-10");
        assert!(!hist.push("clip-10".into(), 101));

        // Oversized clip is ignored
        let huge = "a".repeat(MAX_CLIP_BYTES + 1);
        assert!(!hist.push(huge, 102));
    }

    #[test]
    fn clipboard_query_filters_and_highlights() {
        let mut hist = ClipboardHistory::new(30);
        hist.push("cargo test --lib".into(), 1);
        hist.push("https://example.com/docs".into(), 2);
        hist.push("SELECT * FROM users;".into(), 3);

        let all = hist.query("", 10);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].entry.launch_target, "SELECT * FROM users;");
        assert_eq!(all[0].entry.kind, EntryKind::Clipboard);

        let filtered = hist.query("cargo", 10);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].entry.launch_target, "cargo test --lib");
        assert_eq!(filtered[0].match_indices, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn pinned_clips_survive_eviction_sort_first_and_remove() {
        let mut hist = ClipboardHistory::new(3);
        hist.push("keep-me".into(), 1);
        assert_eq!(hist.toggle_pin("keep-me"), Some(true));
        assert!(hist.is_pinned("keep-me"));

        hist.push("second".into(), 2);
        hist.push("third".into(), 3);
        hist.push("fourth".into(), 4);

        assert_eq!(hist.len(), 3);
        assert!(hist.is_pinned("keep-me"));
        assert!(hist.items().iter().all(|c| c.text != "second"));

        let list = hist.query("", 10);
        assert_eq!(list[0].entry.launch_target, "keep-me");
        assert!(list[0].entry.subtitle.starts_with("Pinned •"));

        // Re-pushing a pinned item keeps it pinned
        assert!(hist.push("keep-me".into(), 5));
        assert!(hist.is_pinned("keep-me"));

        // Unpin & remove
        assert_eq!(hist.toggle_pin("keep-me"), Some(false));
        assert!(hist.remove("keep-me"));
        assert!(!hist.remove("missing"));
        assert_eq!(hist.len(), 2);

        // Reloading persisted pins restores them at the front
        hist.load_pinned_texts(vec!["restored-a".into(), "restored-b".into()]);
        assert_eq!(hist.pinned_texts(), vec!["restored-a", "restored-b"]);
    }
}
