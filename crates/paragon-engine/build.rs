//! Builds tools/spt_bake, the 32-bit baker of the game's SpeedTree trees (issue #31), with Visual
//! Studio's x86 compiler, which `cc` finds whatever environment cargo runs in. Paragon runs it
//! from where it was built (PARAGON_SPT_BAKE, set here). Without the x86 tools the build goes on
//! and Paragon draws no trees, saying why.

use std::path::PathBuf;

fn main() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/spt_bake/spt_bake.cpp");
    println!("cargo:rerun-if-changed={}", source.display());
    #[cfg(windows)]
    {
        let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
        let exe = out.join("spt_bake.exe");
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
        match built {
            Ok(()) => println!("cargo:rustc-env=PARAGON_SPT_BAKE={}", exe.display()),
            Err(e) => {
                println!("cargo:warning=tools/spt_bake not built, so no trees will be drawn: {e}");
                println!("cargo:rustc-env=PARAGON_SPT_BAKE=");
            }
        }
    }
    #[cfg(not(windows))]
    {
        println!("cargo:rustc-env=PARAGON_SPT_BAKE=");
    }
}
