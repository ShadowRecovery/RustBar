//! Command-line options for `RustBar-Setup.exe`.

use rustbar_core::i18n::LanguageSetting;
use std::path::{Path, PathBuf};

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
    pub start_with_windows: bool,
    pub restart_after_crash: bool,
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
            start_with_windows: true,
            restart_after_crash: true,
            launch_after_install: true,
            remove_user_data: false,
            silent: false,
            language: LanguageSetting::Auto,
        }
    }
}

pub fn default_install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("RustBar")
}

/// Where to uninstall from when `--dir` is not given: the folder the uninstaller is in.
pub fn infer_uninstall_dir(
    args: &[String],
    current_exe: Option<&Path>,
    default_dir: PathBuf,
) -> PathBuf {
    if args.iter().any(|a| a == "--dir" || a.starts_with("--dir=")) {
        return default_dir;
    }
    current_exe
        .filter(|exe| {
            exe.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("RustBar-Uninstall.exe"))
        })
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or(default_dir)
}

pub fn parse_cli_args(args: &[String], default_dir: PathBuf) -> InstallOptions {
    let mut opts = InstallOptions::defaults(default_dir);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| args.next().cloned())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        match flag {
            "--uninstall" | "/uninstall" => opts.mode = InstallMode::Uninstall,
            "--verify-bundle" => opts.mode = InstallMode::VerifyBundle,
            "--silent" | "-S" | "/S" | "/silent" => opts.silent = true,
            "--no-autostart" => opts.start_with_windows = false,
            "--no-keep-running" => opts.restart_after_crash = false,
            "--no-launch" => opts.launch_after_install = false,
            "--remove-data" => opts.remove_user_data = true,
            "--dir" => {
                if let Some(dir) = value() {
                    opts.install_dir = PathBuf::from(dir);
                }
            }
            "--lang" => {
                if let Some(lang) = value() {
                    opts.language = LanguageSetting::parse(&lang);
                }
            }
            _ => {}
        }
    }
    opts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn everything_is_on_by_default() {
        let opts = parse_cli_args(&[], PathBuf::from("x"));
        assert_eq!(opts, InstallOptions::defaults(PathBuf::from("x")));
        assert!(opts.start_with_windows && opts.restart_after_crash && opts.launch_after_install);
    }

    #[test]
    fn flags_turn_things_off_and_move_the_folder() {
        let opts = parse_cli_args(
            &args(&["--silent", "--no-autostart", "--no-keep-running", "--no-launch", "--dir", "D:\\bar"]),
            PathBuf::from("x"),
        );
        assert!(opts.silent && !opts.start_with_windows && !opts.restart_after_crash);
        assert!(!opts.launch_after_install);
        assert_eq!(opts.install_dir, PathBuf::from("D:\\bar"));
        let opts = parse_cli_args(&args(&["--uninstall", "--dir=E:\\bar", "--remove-data"]), PathBuf::from("x"));
        assert_eq!(opts.mode, InstallMode::Uninstall);
        assert_eq!(opts.install_dir, PathBuf::from("E:\\bar"));
        assert!(opts.remove_user_data);
    }

    #[test]
    fn the_uninstaller_removes_the_folder_it_is_in() {
        let exe = Path::new("apps").join("bar").join("RustBar-Uninstall.exe");
        let dir = infer_uninstall_dir(&args(&["--uninstall"]), Some(&exe), PathBuf::from("x"));
        assert_eq!(dir, Path::new("apps").join("bar"));
        let other = Path::new("downloads").join("RustBar-Setup.exe");
        let dir = infer_uninstall_dir(&args(&["--uninstall"]), Some(&other), PathBuf::from("x"));
        assert_eq!(dir, PathBuf::from("x"));
    }
}
