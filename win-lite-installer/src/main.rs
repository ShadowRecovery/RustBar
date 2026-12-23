#![cfg_attr(windows, windows_subsystem = "windows")]

use win_lite_installer::{bundle, plan, reg_safety};
use win_lite_installer::plan::{
    default_install_dir, infer_uninstall_dir, parse_cli_args, InstallMode,
};

#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_uninstall = args.iter().any(|a| a == "--uninstall" || a == "/uninstall");
    let default_dir = if is_uninstall {
        infer_uninstall_dir(
            &args,
            std::env::current_exe().ok().as_deref(),
            default_install_dir(),
        )
    } else {
        default_install_dir()
    };
    let opts = parse_cli_args(&args, default_dir);

    match opts.mode {
        InstallMode::VerifyBundle => match engine::verify_embedded_bundle() {
            Ok(_) => std::process::exit(0),
            Err(_) => std::process::exit(1),
        },
        InstallMode::Uninstall if opts.silent => {
            let mut noop = |_p: f32, _msg: &str| {};
            match engine::run_uninstall(&opts, &mut noop) {
                Ok(needs_self_delete) => {
                    if needs_self_delete {
                        engine::schedule_self_delete(&opts.install_dir);
                    }
                    std::process::exit(0);
                }
                Err(_) => std::process::exit(1),
            }
        }
        InstallMode::Install if opts.silent => {
            let mut noop = |_p: f32, _msg: &str| {};
            match engine::run_install(&opts, &mut noop) {
                Ok(_) => std::process::exit(0),
                Err(_) => std::process::exit(1),
            }
        }
        _ => {
            let code = ui::run(opts);
            std::process::exit(code);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WinLite-Setup is a Windows executable.");
    std::process::exit(1);
}
