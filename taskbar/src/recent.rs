//! The files an app opened lately, for its right-click menu: Windows' own Recent folder,
//! narrowed to the file types that open with that app.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_EXECUTABLE};

pub struct RecentFile {
    /// The file's name, as shown in the menu.
    pub name: String,
    /// The shortcut Windows keeps; opening it opens the file.
    pub shortcut: PathBuf,
}

/// The newest `limit` files that open with the program at `exe`.
pub fn files_for(exe: &str, limit: usize) -> Vec<RecentFile> {
    let Some(folder) = std::env::var_os("APPDATA")
        .map(|base| PathBuf::from(base).join(r"Microsoft\Windows\Recent"))
    else {
        return Vec::new();
    };
    let mut entries: Vec<(SystemTime, String, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            let name = path.file_name()?.to_str()?.strip_suffix(".lnk")?.to_string();
            Some((entry.metadata().ok()?.modified().ok()?, name, path))
        })
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0));

    let mut opens_with: HashMap<String, bool> = HashMap::new();
    entries
        .into_iter()
        .filter(|(_, name, _)| {
            extension(name).is_some_and(|ext| {
                *opens_with
                    .entry(ext.clone())
                    .or_insert_with(|| same_program(&handler(&ext), exe))
            })
        })
        .take(limit)
        .map(|(_, name, shortcut)| RecentFile { name, shortcut })
        .collect()
}

/// `.txt` for `notes.txt`; folders and names without a type have none.
fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty() && !ext.contains(' '))
        .then(|| format!(".{}", ext.to_ascii_lowercase()))
}

fn same_program(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// The program Windows opens this file type with.
fn handler(ext: &str) -> String {
    let ext: Vec<u16> = ext.encode_utf16().chain([0]).collect();
    let mut buffer = [0u16; 520];
    let mut length = buffer.len() as u32;
    let found = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_EXECUTABLE,
            PCWSTR(ext.as_ptr()),
            PCWSTR::null(),
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    if found.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..(length as usize).saturating_sub(1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_with_a_file_type_count() {
        assert_eq!(extension("notes.TXT").as_deref(), Some(".txt"));
        assert_eq!(extension("Downloads"), None);
        assert_eq!(extension(".gitignore"), None);
        assert_eq!(extension("v1.2 final"), None);
    }

    #[test]
    fn an_unknown_handler_matches_no_app() {
        assert!(!same_program("", ""));
        assert!(same_program(r"C:\A\App.exe", r"c:\a\app.exe"));
    }
}
