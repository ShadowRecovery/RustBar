//! Zero-dependency internationalization (i18n) with embedded community JSON locales,
//! Windows UI language auto-detection, runtime override files, and live broadcast sync.

use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const WINLITE_LANG_BROADCAST_MSG: &str = "WinLiteLanguageChanged";

const LOCALE_EN: &str = include_str!("../locales/en.json");
const LOCALE_IT: &str = include_str!("../locales/it.json");
const LOCALE_ES: &str = include_str!("../locales/es.json");
const LOCALE_FR: &str = include_str!("../locales/fr.json");
const LOCALE_DE: &str = include_str!("../locales/de.json");
const LOCALE_PT: &str = include_str!("../locales/pt.json");
const LOCALE_JA: &str = include_str!("../locales/ja.json");
const LOCALE_ZH: &str = include_str!("../locales/zh.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    En,
    It,
    Es,
    Fr,
    De,
    Pt,
    Ja,
    Zh,
}

impl Language {
    pub const ALL: &'static [Language] = &[
        Language::En,
        Language::It,
        Language::Es,
        Language::Fr,
        Language::De,
        Language::Pt,
        Language::Ja,
        Language::Zh,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::It => "it",
            Language::Es => "es",
            Language::Fr => "fr",
            Language::De => "de",
            Language::Pt => "pt",
            Language::Ja => "ja",
            Language::Zh => "zh",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::It => "Italiano",
            Language::Es => "Español",
            Language::Fr => "Français",
            Language::De => "Deutsch",
            Language::Pt => "Português",
            Language::Ja => "日本語",
            Language::Zh => "中文",
        }
    }

    pub fn embedded_json(self) -> &'static str {
        match self {
            Language::En => LOCALE_EN,
            Language::It => LOCALE_IT,
            Language::Es => LOCALE_ES,
            Language::Fr => LOCALE_FR,
            Language::De => LOCALE_DE,
            Language::Pt => LOCALE_PT,
            Language::Ja => LOCALE_JA,
            Language::Zh => LOCALE_ZH,
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_ascii_lowercase();
        let primary = norm
            .split(['-', '_'])
            .next()
            .unwrap_or("");
        match primary {
            "en" => Some(Language::En),
            "it" => Some(Language::It),
            "es" => Some(Language::Es),
            "fr" => Some(Language::Fr),
            "de" => Some(Language::De),
            "pt" => Some(Language::Pt),
            "ja" => Some(Language::Ja),
            "zh" => Some(Language::Zh),
            _ => None,
        }
    }

    /// Maps a Windows `LANGID` (from `GetUserDefaultUILanguage`) using its primary language ID.
    pub fn from_win_lang_id(lang_id: u16) -> Self {
        match lang_id & 0x03FF {
            0x10 => Language::It, // LANG_ITALIAN
            0x0A => Language::Es, // LANG_SPANISH
            0x0C => Language::Fr, // LANG_FRENCH
            0x07 => Language::De, // LANG_GERMAN
            0x16 => Language::Pt, // LANG_PORTUGUESE
            0x11 => Language::Ja, // LANG_JAPANESE
            0x04 => Language::Zh, // LANG_CHINESE
            _ => Language::En,    // LANG_ENGLISH / fallback
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LanguageSetting {
    #[default]
    Auto,
    BuiltIn(Language),
    Custom(String),
}

impl LanguageSetting {
    pub fn as_str(&self) -> String {
        match self {
            LanguageSetting::Auto => "auto".to_string(),
            LanguageSetting::BuiltIn(l) => l.code().to_string(),
            LanguageSetting::Custom(code) => code.clone(),
        }
    }

    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
            return LanguageSetting::Auto;
        }
        if let Some(lang) = Language::from_code(trimmed) {
            return LanguageSetting::BuiltIn(lang);
        }
        let clean: String = trimmed
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if clean.is_empty() {
            LanguageSetting::Auto
        } else {
            LanguageSetting::Custom(clean)
        }
    }

    pub fn resolve_code(&self) -> String {
        match self {
            LanguageSetting::Auto => detect_system_language().code().to_string(),
            LanguageSetting::BuiltIn(l) => l.code().to_string(),
            LanguageSetting::Custom(c) => c.clone(),
        }
    }
}

struct I18nState {
    setting: LanguageSetting,
    resolved_code: String,
    en: HashMap<String, String>,
    active: HashMap<String, String>,
}

static STATE: OnceLock<RwLock<I18nState>> = OnceLock::new();

fn state_lock() -> &'static RwLock<I18nState> {
    STATE.get_or_init(|| {
        let en = parse_flat_json(LOCALE_EN);
        RwLock::new(I18nState {
            setting: LanguageSetting::Auto,
            resolved_code: "en".to_string(),
            active: en.clone(),
            en,
        })
    })
}

/// Zero-dependency flat JSON object (`{ "key": "value" }`) parser supporting UTF-8 BOM
/// and standard escape sequences (`\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t`, `\uXXXX`).
pub fn parse_flat_json(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let s = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;

    let skip_ws = |idx: &mut usize| {
        while *idx < chars.len() && chars[*idx].is_whitespace() {
            *idx += 1;
        }
    };

    let parse_string = |idx: &mut usize| -> Option<String> {
        skip_ws(idx);
        if *idx >= chars.len() || chars[*idx] != '"' {
            return None;
        }
        *idx += 1;
        let mut out = String::new();
        while *idx < chars.len() {
            let ch = chars[*idx];
            *idx += 1;
            match ch {
                '"' => return Some(out),
                '\\' => {
                    if *idx >= chars.len() {
                        return None;
                    }
                    let esc = chars[*idx];
                    *idx += 1;
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000C}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            if *idx + 4 > chars.len() {
                                return None;
                            }
                            let hex: String = chars[*idx..*idx + 4].iter().collect();
                            *idx += 4;
                            let code = u32::from_str_radix(&hex, 16).ok()?;
                            if (0xD800..=0xDBFF).contains(&code)
                                && *idx + 6 <= chars.len()
                                && chars[*idx] == '\\'
                                && chars[*idx + 1] == 'u'
                            {
                                let low_hex: String = chars[*idx + 2..*idx + 6].iter().collect();
                                if let Ok(low) = u32::from_str_radix(&low_hex, 16) {
                                    if (0xDC00..=0xDFFF).contains(&low) {
                                        *idx += 6;
                                        let combined =
                                            0x10000 + (((code - 0xD800) << 10) | (low - 0xDC00));
                                        if let Some(c) = char::from_u32(combined) {
                                            out.push(c);
                                            continue;
                                        }
                                    }
                                }
                            }
                            if let Some(c) = char::from_u32(code) {
                                out.push(c);
                            }
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
        None
    };

    skip_ws(&mut i);
    if i >= chars.len() || chars[i] != '{' {
        return map;
    }
    i += 1;

    loop {
        skip_ws(&mut i);
        if i >= chars.len() || chars[i] == '}' {
            break;
        }
        let Some(key) = parse_string(&mut i) else {
            break;
        };
        skip_ws(&mut i);
        if i >= chars.len() || chars[i] != ':' {
            break;
        }
        i += 1;
        let Some(val) = parse_string(&mut i) else {
            break;
        };
        map.insert(key, val);
        skip_ws(&mut i);
        if i < chars.len() && chars[i] == ',' {
            i += 1;
        } else {
            break;
        }
    }
    map
}

pub fn language_file_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("WinLite").join("language.json"))
}

pub fn locales_dir_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("WinLite").join("locales"))
}

fn exe_locales_dir_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("locales")))
}

pub fn load_language_from_path(path: &Path) -> Option<LanguageSetting> {
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        let map = parse_flat_json(trimmed);
        return map.get("language").map(|s| LanguageSetting::parse(s));
    }
    Some(LanguageSetting::parse(trimmed.trim_matches('"')))
}

pub fn save_language_to_path(path: &Path, setting: &LanguageSetting) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = format!("{{\n  \"language\": \"{}\"\n}}\n", setting.as_str());
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json.as_bytes()).is_ok() {
        if std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&tmp);
    }
    std::fs::write(path, json.as_bytes())
}

pub fn load_language_setting() -> LanguageSetting {
    language_file_path()
        .and_then(|p| load_language_from_path(&p))
        .unwrap_or(LanguageSetting::Auto)
}

pub fn save_language_setting(setting: &LanguageSetting) {
    if let Some(path) = language_file_path() {
        let _ = save_language_to_path(&path, setting);
    }
}

pub fn detect_system_language() -> Language {
    #[cfg(windows)]
    {
        let lang_id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        return Language::from_win_lang_id(lang_id);
    }
    #[cfg(not(windows))]
    {
        if let Some(raw) = std::env::var("LC_ALL")
            .ok()
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("LANG").ok())
        {
            if let Some(l) = Language::from_code(&raw) {
                return l;
            }
        }
        Language::En
    }
}

fn load_external_locale_into(map: &mut HashMap<String, String>, dir: &Path, code: &str) {
    let path = dir.join(format!("{code}.json"));
    if let Ok(raw) = std::fs::read_to_string(path) {
        let overrides = parse_flat_json(&raw);
        for (k, v) in overrides {
            map.insert(k, v);
        }
    }
}

fn load_locale_map_with_dirs(code: &str, dirs: &[PathBuf]) -> HashMap<String, String> {
    let mut map = Language::from_code(code)
        .map(|l| parse_flat_json(l.embedded_json()))
        .unwrap_or_default();
    for dir in dirs {
        load_external_locale_into(&mut map, dir, code);
    }
    map
}

fn runtime_locale_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::with_capacity(2);
    if let Some(exe_dir) = exe_locales_dir_path() {
        dirs.push(exe_dir);
    }
    if let Some(user_dir) = locales_dir_path() {
        dirs.push(user_dir);
    }
    dirs
}

pub fn set_active_language(setting: LanguageSetting) {
    let resolved = setting.resolve_code();
    let dirs = runtime_locale_dirs();
    let en = load_locale_map_with_dirs("en", &dirs);
    let active = if resolved == "en" {
        en.clone()
    } else {
        load_locale_map_with_dirs(&resolved, &dirs)
    };
    let mut guard = state_lock().write();
    guard.setting = setting;
    guard.resolved_code = resolved;
    guard.en = en;
    guard.active = active;
}

pub fn init_language() {
    let setting = load_language_setting();
    set_active_language(setting);
}

pub fn reload_language() -> LanguageSetting {
    let setting = load_language_setting();
    set_active_language(setting.clone());
    setting
}

pub fn current_language_setting() -> LanguageSetting {
    state_lock().read().setting.clone()
}

pub fn current_language_code() -> String {
    state_lock().read().resolved_code.clone()
}

pub fn available_settings() -> Vec<LanguageSetting> {
    let mut list = Vec::with_capacity(Language::ALL.len() + 1);
    list.push(LanguageSetting::Auto);
    for &lang in Language::ALL {
        list.push(LanguageSetting::BuiltIn(lang));
    }
    let mut extras: Vec<String> = Vec::new();
    for dir in runtime_locale_dirs() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json")) {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        let code = stem.trim().to_ascii_lowercase();
                        if !code.is_empty()
                            && Language::from_code(&code).is_none()
                            && !extras.contains(&code)
                        {
                            extras.push(code);
                        }
                    }
                }
            }
        }
    }
    extras.sort();
    for code in extras {
        list.push(LanguageSetting::Custom(code));
    }
    list
}

pub fn cycle_language_setting(current: &LanguageSetting) -> LanguageSetting {
    let list = available_settings();
    if list.is_empty() {
        return LanguageSetting::Auto;
    }
    let idx = list.iter().position(|s| s == current).unwrap_or(0);
    list[(idx + 1) % list.len()].clone()
}

pub fn setting_display_label(setting: &LanguageSetting) -> String {
    match setting {
        LanguageSetting::Auto => {
            let detected = detect_system_language();
            format!("Auto ({})", detected.native_name())
        }
        LanguageSetting::BuiltIn(lang) => lang.native_name().to_string(),
        LanguageSetting::Custom(code) => code.to_ascii_uppercase(),
    }
}

/// Looks up `key` in the active locale, falling back to `en.json` and then `fallback`.
pub fn tr(key: &str, fallback: &str) -> String {
    let guard = state_lock().read();
    if let Some(v) = guard.active.get(key) {
        if !v.is_empty() {
            return v.clone();
        }
    }
    if let Some(v) = guard.en.get(key) {
        if !v.is_empty() {
            return v.clone();
        }
    }
    fallback.to_string()
}

#[cfg(windows)]
pub fn broadcast_language_changed() {
    use crate::win_util::to_wide;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        PostMessageW, RegisterWindowMessageW, HWND_BROADCAST,
    };
    let msg_w = to_wide(WINLITE_LANG_BROADCAST_MSG);
    unsafe {
        let msg = RegisterWindowMessageW(PCWSTR(msg_w.as_ptr()));
        if msg != 0 {
            let _ = PostMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(not(windows))]
pub fn broadcast_language_changed() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_flat_json_handles_bom_escapes_and_unicode() {
        let raw = "\u{FEFF}{\n  \"a\": \"hello \\\"world\\\"\\nline2\\\\end\",\n  \"b\": \"caf\\u00e9\",\n  \"c\": \"日本語\"\n}";
        let map = parse_flat_json(raw);
        assert_eq!(map.get("a").map(String::as_str), Some("hello \"world\"\nline2\\end"));
        assert_eq!(map.get("b").map(String::as_str), Some("café"));
        assert_eq!(map.get("c").map(String::as_str), Some("日本語"));
    }

    #[test]
    fn win_lang_id_maps_primary_languages() {
        assert_eq!(Language::from_win_lang_id(0x0410), Language::It); // it-IT
        assert_eq!(Language::from_win_lang_id(0x0810), Language::It); // it-CH
        assert_eq!(Language::from_win_lang_id(0x0409), Language::En); // en-US
        assert_eq!(Language::from_win_lang_id(0x0C0A), Language::Es); // es-ES
        assert_eq!(Language::from_win_lang_id(0x040C), Language::Fr); // fr-FR
        assert_eq!(Language::from_win_lang_id(0x0407), Language::De); // de-DE
        assert_eq!(Language::from_win_lang_id(0x0416), Language::Pt); // pt-BR
        assert_eq!(Language::from_win_lang_id(0x0411), Language::Ja); // ja-JP
        assert_eq!(Language::from_win_lang_id(0x0804), Language::Zh); // zh-CN
        assert_eq!(Language::from_win_lang_id(0x0415), Language::En); // unmapped -> en
    }

    #[test]
    fn all_embedded_locales_parse_and_match_english_keys() {
        let en = parse_flat_json(LOCALE_EN);
        assert!(en.len() >= 60, "expected >=60 English keys, got {}", en.len());
        for &lang in Language::ALL {
            let map = parse_flat_json(lang.embedded_json());
            assert_eq!(
                map.len(),
                en.len(),
                "locale {} key count {} != en {}",
                lang.code(),
                map.len(),
                en.len()
            );
            for key in en.keys() {
                assert!(
                    map.get(key).is_some_and(|v| !v.is_empty()),
                    "locale {} missing or empty key: {}",
                    lang.code(),
                    key
                );
            }
        }
    }

    #[test]
    fn language_setting_parse_roundtrip_and_cycle() {
        assert_eq!(LanguageSetting::parse("auto"), LanguageSetting::Auto);
        assert_eq!(LanguageSetting::parse(""), LanguageSetting::Auto);
        assert_eq!(LanguageSetting::parse("it-IT"), LanguageSetting::BuiltIn(Language::It));
        assert_eq!(LanguageSetting::parse("pl"), LanguageSetting::Custom("pl".to_string()));
        assert_eq!(LanguageSetting::BuiltIn(Language::It).as_str(), "it");

        let mut s = LanguageSetting::Auto;
        s = cycle_language_setting(&s);
        assert_eq!(s, LanguageSetting::BuiltIn(Language::En));
        s = cycle_language_setting(&s);
        assert_eq!(s, LanguageSetting::BuiltIn(Language::It));
    }

    #[test]
    fn external_locale_override_merges_over_embedded() {
        let tmp = std::env::temp_dir().join(format!("winlite-i18n-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create temp dir");
        std::fs::write(
            tmp.join("it.json"),
            r#"{"setup.title": "Win-Lite Personalizzato"}"#,
        )
        .expect("write override");
        let merged = load_locale_map_with_dirs("it", &[tmp.clone()]);
        assert_eq!(
            merged.get("setup.title").map(String::as_str),
            Some("Win-Lite Personalizzato")
        );
        // Non-overridden keys remain intact from embedded it.json
        assert!(merged.contains_key("common.cancel"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn language_file_roundtrips() {
        let path = std::env::temp_dir().join(format!("winlite-lang-file-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        save_language_to_path(&path, &LanguageSetting::BuiltIn(Language::It)).expect("save");
        assert_eq!(
            load_language_from_path(&path),
            Some(LanguageSetting::BuiltIn(Language::It))
        );
        let _ = std::fs::remove_file(&path);
    }
}
