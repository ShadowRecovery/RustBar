//! CLI argument parsing and installation options for `WinLite-Setup.exe`.

use std::path::{Path, PathBuf};
use win_lite_core::i18n::LanguageSetting;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    Install,
    Uninstall,
    VerifyBundle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOptions {
    pub mode: InstallMode,
    pub install_dir: PathBuf,
    pub install_quicksearch: bool,
    pub install_explorer: bool,
    pub install_taskbar: bool,
    pub start_with_windows: bool,
    pub create_desktop_shortcut: bool,
    pub launch_after_install: bool,
    pub remove_user_data: bool,
    pub silent: bool,
    pub language: LanguageSetting,
}

impl InstallOptions {
    pub fn defaults(install_dir: PathBuf) -> Self {
        Self {
            mode: InstallMode::Install,
            install_dir,
            install_quicksearch: true,
            install_explorer: true,
            install_taskbar: true,
            start_with_windows: true,
            create_desktop_shortcut: false,
            launch_after_install: true,
            remove_user_data: false,
            silent: false,
            language: LanguageSetting::Auto,
        }
    }

    pub fn any_component_selected(&self) -> bool {
        self.install_quicksearch || self.install_explorer || self.install_taskbar
    }
}

pub fn default_install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("WinLite"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\WinLite"))
}

/// Infers the install directory during uninstall when `--dir` is not explicitly supplied.
/// If the running executable is `WinLite-Uninstall.exe` or resides next to a `bin/` folder,
/// its parent directory is used instead of `default_dir`.
pub fn infer_uninstall_dir(
    args: &[String],
    current_exe: Option<&Path>,
    default_dir: PathBuf,
) -> PathBuf {
    let has_explicit_dir = args
        .iter()
        .any(|a| a == "--dir" || a.starts_with("--dir="));
    if has_explicit_dir {
        return default_dir;
    }
    if let Some(exe) = current_exe {
        if let Some(parent) = exe.parent() {
            let is_uninstaller_name = exe
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("WinLite-Uninstall.exe"));
            if is_uninstaller_name || parent.join("bin").is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    default_dir
}

pub fn parse_cli_args(args: &[String], default_dir: PathBuf) -> InstallOptions {
    let mut opts = InstallOptions::defaults(default_dir);
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(dir_val) = arg.strip_prefix("--dir=") {
            if !dir_val.trim().is_empty() {
                opts.install_dir = PathBuf::from(dir_val.trim());
            }
        } else if let Some(lang_val) = arg.strip_prefix("--lang=") {
            if !lang_val.trim().is_empty() {
                opts.language = LanguageSetting::parse(lang_val);
            }
        } else {
            match arg {
                "--uninstall" | "/uninstall" => opts.mode = InstallMode::Uninstall,
                "--verify-bundle" => opts.mode = InstallMode::VerifyBundle,
                "--silent" | "-S" | "/S" | "/silent" => opts.silent = true,
                "--dir" => {
                    if let Some(next) = args.get(i + 1) {
                        if !next.trim().is_empty() {
                            opts.install_dir = PathBuf::from(next.trim());
                        }
                        i += 1;
                    }
                }
                "--lang" => {
                    if let Some(next) = args.get(i + 1) {
                        if !next.trim().is_empty() {
                            opts.language = LanguageSetting::parse(next);
                        }
                        i += 1;
                    }
                }
                "--no-taskbar" => opts.install_taskbar = false,
                "--no-explorer" => opts.install_explorer = false,
                "--no-quicksearch" => opts.install_quicksearch = false,
                "--no-autostart" => opts.start_with_windows = false,
                "--no-launch" => opts.launch_after_install = false,
                "--desktop-shortcut" => opts.create_desktop_shortcut = true,
                "--remove-data" => opts.remove_user_data = true,
                _ => {}
            }
        }
        i += 1;
    }
    opts
}

/// Returns the executables enabled for registration/launch; `win-lite-settings.exe` is always included.
pub fn selected_binaries(opts: &InstallOptions) -> Vec<&'static str> {
    let mut list = Vec::with_capacity(4);
    if opts.install_quicksearch {
        list.push("quicksearch.exe");
    }
    if opts.install_explorer {
        list.push("rust-explorer.exe");
    }
    if opts.install_taskbar {
        list.push("rust-taskbar.exe");
    }
    list.push("win-lite-settings.exe");
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn cli_defaults_enable_suite_and_autostart() {
        let def = PathBuf::from(r"C:\Users\Test\AppData\Local\WinLite");
        let opts = parse_cli_args(&[], def.clone());
        assert_eq!(opts.mode, InstallMode::Install);
        assert_eq!(opts.install_dir, def);
        assert!(opts.install_quicksearch);
        assert!(opts.install_explorer);
        assert!(opts.install_taskbar);
        assert!(opts.start_with_windows);
        assert!(!opts.create_desktop_shortcut);
        assert!(opts.launch_after_install);
        assert!(!opts.remove_user_data);
        assert!(!opts.silent);
        assert_eq!(selected_binaries(&opts).len(), 4);
    }

    #[test]
    fn cli_parses_custom_install_flags() {
        let def = PathBuf::from("default");
        let opts = parse_cli_args(
            &s(&[
                "--dir=D:\\Apps\\WinLite",
                "--no-taskbar",
                "--no-autostart",
                "--no-launch",
                "--desktop-shortcut",
                "--silent",
            ]),
            def,
        );
        assert_eq!(opts.mode, InstallMode::Install);
        assert_eq!(opts.install_dir, PathBuf::from(r"D:\Apps\WinLite"));
        assert!(!opts.install_taskbar);
        assert!(opts.install_quicksearch);
        assert!(opts.install_explorer);
        assert!(!opts.start_with_windows);
        assert!(!opts.launch_after_install);
        assert!(opts.create_desktop_shortcut);
        assert!(opts.silent);
        assert_eq!(
            selected_binaries(&opts),
            vec!["quicksearch.exe", "rust-explorer.exe", "win-lite-settings.exe"]
        );
    }

    #[test]
    fn cli_parses_uninstall_and_verify_modes() {
        let def = PathBuf::from("default");
        let un = parse_cli_args(&s(&["--uninstall", "--silent", "--remove-data"]), def.clone());
        assert_eq!(un.mode, InstallMode::Uninstall);
        assert!(un.silent);
        assert!(un.remove_user_data);

        let vb = parse_cli_args(&s(&["--verify-bundle", "--dir", r"C:\Custom"]), def);
        assert_eq!(vb.mode, InstallMode::VerifyBundle);
        assert_eq!(vb.install_dir, PathBuf::from(r"C:\Custom"));

        let lang_eq = parse_cli_args(&s(&["--lang=it"]), PathBuf::from("d"));
        assert_eq!(lang_eq.language, LanguageSetting::parse("it"));
        let lang_sp = parse_cli_args(&s(&["--lang", "fr"]), PathBuf::from("d"));
        assert_eq!(lang_sp.language, LanguageSetting::parse("fr"));
    }

    #[test]
    fn infer_uninstall_dir_respects_explicit_dir_and_uninstaller_location() {
        let def = PathBuf::from("/default/WinLite");
        let custom_uninst = Path::new("/custom/WinLite/WinLite-Uninstall.exe");
        let inferred = infer_uninstall_dir(&s(&["--uninstall"]), Some(custom_uninst), def.clone());
        assert_eq!(inferred, PathBuf::from("/custom/WinLite"));

        // Explicit --dir wins (parse_cli_args will override default_dir)
        let explicit = infer_uninstall_dir(
            &s(&["--uninstall", "--dir=/override/WinLite"]),
            Some(custom_uninst),
            def.clone(),
        );
        assert_eq!(explicit, def);

        // Setup exe in Downloads without a bin/ dir falls back to default_dir
        let downloads_setup = Path::new("/home/alice/Downloads/WinLite-Setup.exe");
        let fallback =
            infer_uninstall_dir(&s(&["--uninstall"]), Some(downloads_setup), def.clone());
        assert_eq!(fallback, def);

        // Executable next to an actual bin/ directory infers its parent
        let tmp = std::env::temp_dir().join(format!("winlite-infer-test-{}", std::process::id()));
        let bin = tmp.join("bin");
        let _ = std::fs::create_dir_all(&bin);
        let setup_in_install = tmp.join("setup.exe");
        let inferred_bin =
            infer_uninstall_dir(&s(&["--uninstall"]), Some(&setup_in_install), def.clone());
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(inferred_bin, tmp);
    }
}
