//! Embeds `assets/paragon.ico` as Win32 icon resource ID 1 in `paragon.exe` on Windows.
//!
//! Explorer, Start Menu, shortcuts, and the running window (`app::window::apply_executable_window_icon`)
//! all read from this single embedded resource so no duplicate icon bytes are linked into the binary.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icon = manifest.join("assets").join("paragon.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if !icon.is_file() {
        println!("cargo:warning=missing Windows icon asset: {}", icon.display());
        return;
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = out.join("paragon.rc");
    let res_path = out.join("paragon.res");
    // Forward slashes avoid RC backslash escaping while remaining valid Windows paths.
    let icon_rc_path = icon.to_string_lossy().replace('\\', "/");
    if let Err(e) = std::fs::write(&rc_path, format!("1 ICON \"{icon_rc_path}\"\n")) {
        println!("cargo:warning=could not write paragon.rc: {e}");
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; paragon.exe will be built without an embedded icon");
        return;
    };

    let output = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .output();
    match output {
        Ok(o) if o.status.success() && res_path.is_file() => {
            println!("cargo:rustc-link-arg-bin=paragon={}", res_path.display());
        }
        Ok(o) => {
            let stderr = String::from_utf8_lossy(&o.stderr);
            let stdout = String::from_utf8_lossy(&o.stdout);
            println!("cargo:warning=rc.exe failed ({stdout}{stderr}); paragon.exe will have no embedded icon");
        }
        Err(e) => {
            println!("cargo:warning=could not run {}: {e}", rc_exe.display());
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits_bin)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions
        .into_iter()
        .rev()
        .map(|dir| dir.join(arch).join("rc.exe"))
        .find(|candidate| candidate.is_file())
}
