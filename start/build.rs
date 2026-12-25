use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=../assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/rustbar.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let res = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing")).join("resources.res");
    let status = Command::new(resource_compiler())
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("resources.rc")
        .status()
        .expect("Failed to run rc.exe: install the Windows SDK (Visual Studio Build Tools)");
    assert!(status.success(), "rc.exe failed with {status}");

    println!("cargo:rustc-link-arg-bins={}", res.display());
}

include!("../build_support.rs");
