//! Builds `native/` (PhysX 5.9.1 collision/CCT queries and FFmpeg Bink video decoding) with CMake
//! and links it. The tree is `build/native` at the workspace's root, not `OUT_DIR`, so a `cargo clean`
//! or another profile doesn't rerun vcpkg's install on Windows.
//!
//! PhysX is built once per key in a shared folder (`../native-build/physx-<key>`), which `native/`
//! then links against.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("could not run {command:?}: {e}"));
    assert!(status.success(), "{command:?} failed");
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let native = root.join("native");
    let build = root.join("build").join("native");
    let install = root.join("build").join("native-install");

    let configure: Vec<String> = if cfg!(target_os = "windows") {
        let vcpkg = env::var("VCPKG_ROOT").unwrap_or_else(|_| r"C:\vcpkg".into());
        vec![
            "-GNinja".to_owned(),
            "-DCMAKE_BUILD_TYPE=RelWithDebInfo".to_owned(),
            format!(
                "-DCMAKE_TOOLCHAIN_FILE={}",
                Path::new(&vcpkg).join("scripts/buildsystems/vcpkg.cmake").display()
            ),
            "-DVCPKG_TARGET_TRIPLET=x64-windows-static-md".to_owned(),
            format!("-DVCPKG_MANIFEST_DIR={}", native.display()),
        ]
    } else {
        vec!["-GNinja".to_owned(), "-DCMAKE_BUILD_TYPE=RelWithDebInfo".to_owned()]
    };

    let physx = prebuilt(
        root,
        "physx",
        &configure,
        &std::fs::read(native.join("physx.cmake")).unwrap(),
    );

    let configured = build.join("native-config.txt");
    let wanted = format!("paragon_native\n{}", physx.display());
    if !build.join("CMakeCache.txt").exists() || std::fs::read_to_string(&configured).ok().as_deref() != Some(&*wanted)
    {
        if build.exists() {
            let _ = std::fs::remove_dir_all(&build);
        }
        run(Command::new("cmake")
            .arg("-S")
            .arg(&native)
            .arg("-B")
            .arg(&build)
            .args(&configure)
            .arg(format!("-DPHYSX_PREBUILT={}", physx.display()))
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", install.display())));
        std::fs::write(&configured, &wanted).expect("record what the native tree is configured with");
    }
    run(Command::new("cmake").arg("--build").arg(&build));
    run(Command::new("cmake").arg("--install").arg(&build));

    let stamp = format!("checkout-{:08x}", fnv(FNV_OFFSET, root.as_os_str().as_encoded_bytes()));
    std::fs::File::create(install.join(&stamp))
        .and_then(|file| file.set_modified(std::time::SystemTime::UNIX_EPOCH))
        .expect("stamp the checkout this run linked");
    println!("cargo:rerun-if-changed=../../build/native-install/{stamp}");

    println!("cargo:rustc-link-search=native={}", physx.join("lib").display());
    println!("cargo:rustc-link-search=native={}", install.join("lib").display());
    for lib in [
        "paragon_native",
        "paragon_PhysXCharacterKinematic",
        "paragon_PhysXExtensions",
        "paragon_PhysX",
        "paragon_PhysXPvdSDK",
        "paragon_PhysXCooking",
        "paragon_PhysXCommon",
        "paragon_PhysXFoundation",
    ] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    if cfg!(target_os = "windows") {
        for lib in ["avformat", "avcodec", "avutil"] {
            println!("cargo:rustc-link-lib=static={lib}");
        }
        // Shell known-folders (Documents), registry (SetupLanguage), and FFmpeg's Windows deps.
        for lib in [
            "ole32", "shell32", "advapi32", "bcrypt", "user32", "ws2_32", "secur32", "mfuuid", "strmiids", "mfplat",
            "mf",
        ] {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    } else if cfg!(target_os = "macos") {
        for dir in ["/opt/homebrew/lib", "/usr/local/lib"] {
            if Path::new(dir).exists() {
                println!("cargo:rustc-link-search=native={dir}");
            }
        }
        for lib in ["c++", "avformat", "avcodec", "avutil"] {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    } else {
        for lib in ["stdc++", "avformat", "avcodec", "avutil"] {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    }

    println!("cargo:rerun-if-changed={}", native.display());
}

const FNV_OFFSET: u32 = 0x811c_9dc5;
const FNV_PRIME: u32 = 0x0100_0193;

fn fnv(h: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(h, |h, &b| (h ^ u32::from(b)).wrapping_mul(FNV_PRIME))
}

fn os_lock(path: &Path) -> std::fs::File {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap();
    file.lock().unwrap();
    file
}

fn prebuilt(root: &Path, part: &str, configure: &[String], source: &[u8]) -> PathBuf {
    let native = root.join("native");
    let recipe = std::fs::read(native.join("prebuilt/CMakeLists.txt")).expect("native/prebuilt/CMakeLists.txt");
    let manifest_dir = format!("-DVCPKG_MANIFEST_DIR={}", native.display());
    let line = configure
        .iter()
        .filter(|flag| **flag != manifest_dir)
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let manifest = std::fs::read(native.join("vcpkg.json")).expect("native/vcpkg.json");
    let manifest_configuration =
        std::fs::read(native.join("vcpkg-configuration.json")).expect("native/vcpkg-configuration.json");
    let key = [line.as_bytes(), &manifest, &manifest_configuration, &recipe, source]
        .iter()
        .fold(FNV_OFFSET, |h, b| fnv(h, b));
    let dir = root
        .parent()
        .unwrap()
        .join("native-build")
        .join(format!("{part}-{key:08x}"));
    let done = dir.join("done");
    if done.exists() {
        return dir;
    }
    std::fs::create_dir_all(&dir).unwrap();
    let _held = os_lock(&dir.join("build.lock"));
    if done.exists() {
        return dir;
    }
    let build = dir.join("build");
    run(Command::new("cmake")
        .arg("-S")
        .arg(native.join("prebuilt"))
        .arg("-B")
        .arg(&build)
        .args(configure)
        .arg(format!("-DPART={part}"))
        .arg(format!("-DCMAKE_INSTALL_PREFIX={}", dir.display())));
    run(Command::new("cmake").arg("--build").arg(&build));
    run(Command::new("cmake").arg("--install").arg(&build));
    std::fs::write(&done, "").unwrap();
    dir
}
