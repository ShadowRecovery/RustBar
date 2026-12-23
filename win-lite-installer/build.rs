use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BUNDLE_MAGIC: &[u8; 4] = b"WLBN";
const BUNDLE_VERSION: u32 = 1;
const SUITE_BINARIES: &[&str] = &[
    "quicksearch.exe",
    "rust-explorer.exe",
    "rust-taskbar.exe",
    "win-lite-settings.exe",
];

fn pack_payload(payload_dir: &Path, out_path: &Path) -> Result<bool, String> {
    let mut entries = Vec::with_capacity(SUITE_BINARIES.len());
    for &name in SUITE_BINARIES {
        let p = payload_dir.join(name);
        println!("cargo:rerun-if-changed={}", p.display());
        if !p.is_file() {
            return Ok(false);
        }
        let raw = fs::read(&p).map_err(|e| format!("failed reading {}: {e}", p.display()))?;
        let crc = crc32fast::hash(&raw);
        let comp = miniz_oxide::deflate::compress_to_vec(&raw, 8);
        entries.push((name, raw.len() as u32, crc, comp));
    }

    let mut out = Vec::new();
    out.extend_from_slice(BUNDLE_MAGIC);
    out.extend_from_slice(&BUNDLE_VERSION.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (name, raw_len, crc, comp) in entries {
        let nb = name.as_bytes();
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&raw_len.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&comp);
    }

    fs::write(out_path, &out)
        .map_err(|e| format!("failed writing {}: {e}", out_path.display()))?;
    Ok(true)
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_embedded_payload)");
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=../assets/win-lite.manifest");
    println!("cargo:rerun-if-changed=assets/win-lite-setup.ico");
    println!("cargo:rerun-if-env-changed=WINLITE_PAYLOAD_DIR");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let res_path = out_dir.join("resources.res");

    let status = Command::new("zig")
        .args(["rc", "/fo"])
        .arg(&res_path)
        .arg("resources.rc")
        .status()
        .expect("Failed to run `zig rc`");

    if !status.success() {
        panic!("`zig rc` failed with status {status}");
    }

    println!("cargo:rustc-link-arg-bins={}", res_path.display());

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("MANIFEST_DIR missing"));
    let payload_dir = env::var_os("WINLITE_PAYLOAD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir.join("..").join("bin"));
    let payload_out = out_dir.join("payload.bin");

    match pack_payload(&payload_dir, &payload_out) {
        Ok(true) => {
            println!("cargo:rustc-cfg=has_embedded_payload");
        }
        Ok(false) => {
            let _ = fs::write(&payload_out, b"");
        }
        Err(e) => panic!("{e}"),
    }
}
