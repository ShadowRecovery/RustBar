//! Cross-platform safety checks for HKCU `.reg` backups and Explorer command strings.

/// Decodes raw bytes from a Windows `.reg` file (`reg.exe export` writes UTF-16LE with BOM,
/// while older tools or manual edits may write UTF-16BE or UTF-8).
pub fn decode_reg_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        let trimmed = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(trimmed).into_owned()
    }
}

/// Returns `true` if a shell command string references Win-Lite's `rust-explorer` executable.
pub fn is_winlite_explorer_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("rust-explorer.exe") || lower.contains("rust-explorer")
}

/// Returns `true` if a `.reg` backup contains Win-Lite's `rust-explorer` command OR an empty
/// `DelegateExecute` override under a `Folder\shell\open` section (which breaks virtual shell
/// folders such as Control Panel `::{26EE0668-A00A-44D7-9371-BEB064C98683}`).
pub fn reg_file_is_poisoned(bytes: &[u8]) -> bool {
    let text = decode_reg_bytes(bytes);
    let mut in_folder_open_section = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.contains("rust-explorer.exe") || lower.contains("rust-explorer") {
            return true;
        }
        if lower.starts_with('[') && lower.ends_with(']') {
            in_folder_open_section = lower.contains(r"\classes\folder\shell\open");
            continue;
        }
        if in_folder_open_section {
            let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
            if compact == r#""delegateexecute"="""# {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_utf16le_with_bom(s: &str) -> Vec<u8> {
        let mut out = vec![0xFF, 0xFE];
        for unit in s.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    #[test]
    fn decode_reg_bytes_handles_utf16le_utf16be_and_utf8() {
        let sample = "Windows Registry Editor Version 5.00\r\n";
        let le = encode_utf16le_with_bom(sample);
        assert_eq!(decode_reg_bytes(&le), sample);

        let mut be = vec![0xFE, 0xFF];
        for unit in sample.encode_utf16() {
            be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_reg_bytes(&be), sample);

        let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_bom.extend_from_slice(sample.as_bytes());
        assert_eq!(decode_reg_bytes(&utf8_bom), sample);
        assert_eq!(decode_reg_bytes(sample.as_bytes()), sample);
    }

    #[test]
    fn identifies_winlite_explorer_commands() {
        assert!(is_winlite_explorer_command(
            r#""C:\Users\alice\AppData\Local\WinLite\bin\rust-explorer.exe" "%1""#
        ));
        assert!(is_winlite_explorer_command(r"C:\Apps\RUST-EXPLORER.EXE %1"));
        assert!(!is_winlite_explorer_command(r#"%SystemRoot%\Explorer.exe"#));
        assert!(!is_winlite_explorer_command(
            r#""C:\Program Files\OtherFM\fm.exe" "%1""#
        ));
    }

    #[test]
    fn clean_third_party_reg_backup_is_not_poisoned() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\MyTool\\command]\r\n\
@=\"\\\"C:\\\\Tools\\\\mytool.exe\\\" \\\"%V\\\"\"\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Folder\\shell\\open\\command]\r\n\
\"DelegateExecute\"=\"{11dbb47c-a525-400b-9e80-a54615a090c0}\"\r\n";
        assert!(!reg_file_is_poisoned(reg.as_bytes()));
        assert!(!reg_file_is_poisoned(&encode_utf16le_with_bom(reg)));
    }

    #[test]
    fn poisoned_rust_explorer_utf16le_backup_is_detected() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\open\\command]\r\n\
@=\"\\\"C:\\\\Users\\\\alice\\\\AppData\\\\Local\\\\WinLite\\\\bin\\\\rust-explorer.exe\\\" \\\"%1\\\"\"\r\n\
\"DelegateExecute\"=\"\"\r\n";
        assert!(reg_file_is_poisoned(&encode_utf16le_with_bom(reg)));
        assert!(reg_file_is_poisoned(reg.as_bytes()));
    }

    #[test]
    fn poisoned_empty_delegate_execute_under_folder_open_is_detected() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Folder\\shell\\open\\command]\r\n\
@=\"\\\"C:\\\\Some\\\\Missing.exe\\\" \\\"%1\\\"\"\r\n\
\"DelegateExecute\" = \"\"\r\n";
        assert!(reg_file_is_poisoned(reg.as_bytes()));
        assert!(reg_file_is_poisoned(&encode_utf16le_with_bom(reg)));
    }

    #[test]
    fn empty_delegate_execute_under_other_section_is_not_flagged_by_folder_rule() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\open\\command]\r\n\
@=\"\\\"C:\\\\Program Files\\\\TotalCmd\\\\TOTALCMD64.EXE\\\" \\\"%1\\\"\"\r\n\
\"DelegateExecute\"=\"\"\r\n";
        assert!(!reg_file_is_poisoned(reg.as_bytes()));
    }
}
