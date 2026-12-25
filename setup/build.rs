use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROGRAM: &str = "rustbar.exe";

/// The installer carries the program, compressed. Build `rustbar` first.
fn pack(program: &Path, out: &Path) -> std::io::Result<()> {
    let raw = fs::read(program)?;
    let packed = miniz_oxide::deflate::compress_to_vec(&raw, 8);
    let mut bytes = b"RBAR".to_vec();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(PROGRAM.len() as u16).to_le_bytes());
    bytes.extend_from_slice(PROGRAM.as_bytes());
    bytes.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&crc32fast::hash(&raw).to_le_bytes());
    bytes.extend_from_slice(&(packed.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&packed);
    fs::write(out, bytes)
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_embedded_payload)");
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=../assets/app.manifest");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let res = out_dir.join("resources.res");
    let status = Command::new(resource_compiler())
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("resources.rc")
        .status()
        .expect("Failed to run rc.exe: install the Windows SDK (Visual Studio Build Tools)");
    assert!(status.success(), "rc.exe failed with {status}");
    println!("cargo:rustc-link-arg-bins={}", res.display());

    // The program is in the profile folder, somewhere above OUT_DIR; how far above has
    // changed between Cargo versions, so look for it.
    let built = out_dir.ancestors().map(|dir| dir.join(PROGRAM)).find(|path| path.is_file());
    if let Some(built) = built {
        println!("cargo:rerun-if-changed={}", built.display());
        pack(&built, &out_dir.join("payload.bin")).expect("failed packing the program");
        println!("cargo:rustc-cfg=has_embedded_payload");
    } else {
        println!("cargo:warning={PROGRAM} is not built yet, so this installer will be empty");
    }
}

include!("../build_support.rs");
