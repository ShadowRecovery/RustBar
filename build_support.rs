// Shared by the build scripts.

/// `rc.exe` from the newest installed Windows SDK, so that a plain `cargo build` works outside
/// a Developer PowerShell. Falls back to whatever is on `PATH`.
fn resource_compiler() -> PathBuf {
    let arch = match std::env::var("HOST").unwrap_or_default() {
        host if host.starts_with("aarch64") => "arm64",
        host if host.starts_with("i686") => "x86",
        _ => "x64",
    };
    let programs = std::env::var_os("ProgramFiles(x86)").unwrap_or_default();
    let sdk = PathBuf::from(programs).join(r"Windows Kits\10\bin");
    let mut found: Vec<PathBuf> = std::fs::read_dir(sdk)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path().join(arch).join("rc.exe")))
        .filter(|path| path.is_file())
        .collect();
    found.sort();
    found.pop().unwrap_or_else(|| PathBuf::from("rc.exe"))
}
