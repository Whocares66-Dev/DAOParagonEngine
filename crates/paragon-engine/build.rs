//! Builds tools/spt_bake, the 32-bit baker of the game's SpeedTree trees (issue #31):
//! - On Windows, with Visual Studio's x86 compiler (`cl.exe`).
//! - On macOS / Linux, with `i686-w64-mingw32-g++` (run via Wine against the game's `speedtreert.dll`).
//!
//! Copies `spt_bake.exe` alongside the Cargo target binaries (`target/<profile>/spt_bake.exe`) without
//! embedding any absolute build-machine path into compiled binaries. Without a 32-bit compiler the build
//! succeeds and Paragon still loads any pre-baked trees from `<game>/paragon/speedtree`.

use std::path::PathBuf;

fn main() {
    // The folder is asked for as the script runs, not compiled in: cargo reuses a built script for another checkout
    // that shares the target directory, and a compiled-in path would still name the checkout it was built in.
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let source = PathBuf::from(manifest).join("../../tools/spt_bake/spt_bake.cpp");
    println!("cargo:rerun-if-changed={}", source.display());
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let exe = out.join("spt_bake.exe");

    #[cfg(windows)]
    let built = match cc::windows_registry::find("x86", "cl.exe") {
        Some(mut cl) => cl
            .current_dir(&out)
            .args(["/nologo", "/std:c++17", "/EHsc", "/O2", "/W4", "/MT"])
            .arg(&source)
            .arg(format!("/Fe:{}", exe.display()))
            .output()
            .map_err(|e| e.to_string())
            .and_then(|o| {
                if o.status.success() {
                    Ok(())
                } else {
                    Err(String::from_utf8_lossy(&o.stdout).into_owned())
                }
            }),
        None => Err("no Visual Studio x86 compiler".into()),
    };

    #[cfg(not(windows))]
    let built = std::process::Command::new("i686-w64-mingw32-g++")
        .args([
            "-std=c++17",
            "-O2",
            "-Wall",
            "-Wextra",
            "-municode",
            "-static",
            "-static-libgcc",
            "-static-libstdc++",
        ])
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .map_err(|e| format!("no i686-w64-mingw32-g++ compiler ({e})"))
        .and_then(|o| {
            if o.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&o.stderr).into_owned())
            }
        });

    match built {
        Ok(()) => {
            // Stage next to `target/<profile>` binaries. Works for both Cargo's classic
            // (`target/<profile>/build/<pkg>-<hash>/out`) and build-dir-new-layout
            // (`target/<profile>/build/<pkg>/<hash>/out`) paths.
            if let Some(profile_dir) = out
                .ancestors()
                .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
                .and_then(|build_dir| build_dir.parent())
            {
                let _ = std::fs::copy(&exe, profile_dir.join("spt_bake.exe"));
            }
        }
        Err(e) => {
            println!(
                "cargo:warning=tools/spt_bake not built (pre-baked <game>/paragon/speedtree cache will still load): {e}"
            );
        }
    }
}
