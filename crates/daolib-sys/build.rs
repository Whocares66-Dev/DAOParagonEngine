//! Builds native/ (DAOLib's core and Paragon's C ABI shim over it) with CMake
//! and links it. The tree is build/native at the workspace's root, not
//! OUT_DIR, so a `cargo clean` or another profile doesn't rerun vcpkg's
//! install (minutes). CMake, Ninja and cl come from Visual Studio's developer
//! environment: run cargo through tools/build.ps1, which imports it.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("could not run {command:?}: {e} (build through tools/build.ps1)"));
    assert!(status.success(), "{command:?} failed");
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let native = root.join("native");
    let build = root.join("build").join("native");
    let install = root.join("build").join("native-install");
    let daolib = env::var("DAOLIB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.parent().unwrap().join("DAOLib"));
    let vcpkg = env::var("VCPKG_ROOT").unwrap_or_else(|_| r"C:\vcpkg".into());

    if !build.join("CMakeCache.txt").exists() {
        run(Command::new("cmake")
            .arg("-S")
            .arg(&native)
            .arg("-B")
            .arg(&build)
            .args(["-G", "Ninja", "-DCMAKE_BUILD_TYPE=RelWithDebInfo"])
            .arg(format!(
                "-DCMAKE_TOOLCHAIN_FILE={}",
                Path::new(&vcpkg).join("scripts/buildsystems/vcpkg.cmake").display()
            ))
            .arg("-DVCPKG_TARGET_TRIPLET=x64-windows-static-md")
            .arg(format!("-DDAOLIB_DIR={}", daolib.display()))
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", install.display())));
    }
    run(Command::new("cmake").arg("--build").arg(&build));
    run(Command::new("cmake").arg("--install").arg(&build));

    println!("cargo:rustc-link-search=native={}", install.join("lib").display());
    for lib in [
        "daolib_shim",
        "daolib_core",
        "paragon_PhysXCharacterKinematic",
        "paragon_PhysXExtensions",
        "paragon_PhysX",
        "paragon_PhysXPvdSDK",
        "paragon_PhysXCooking",
        "paragon_PhysXCommon",
        "paragon_PhysXFoundation",
        "DirectXTex",
        "avformat",
        "avcodec",
        "avutil",
    ] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    // The registry, known folders and COM, which the core and DirectXTex call; FFmpeg's randomness and sockets.
    for lib in [
        "ole32", "shell32", "advapi32", "bcrypt", "user32", "ws2_32", "secur32", "mfuuid", "strmiids", "mfplat", "mf",
    ] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }

    println!("cargo:rerun-if-changed={}", native.display());
    println!("cargo:rerun-if-changed={}", daolib.join("src/dao/core").display());
    println!("cargo:rerun-if-env-changed=DAOLIB_DIR");
}
