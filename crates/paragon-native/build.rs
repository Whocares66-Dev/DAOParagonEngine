//! Builds `native/` (PhysX 5.9.1 collision/CCT queries and FFmpeg Bink video decoding) with CMake
//! and links it. The tree is `build/<target>/native` at the workspace's root, not `OUT_DIR`, so a
//! `cargo clean` or another profile doesn't rerun vcpkg's install on Windows, while different targets
//! stay isolated and concurrent builds serialize on a per-target lock.
//!
//! PhysX is built once per target+toolchain key in a shared folder
//! (`../native-build/physx-<target>-<key>`), which `native/` then links against.

mod build_plan;

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("could not run {command:?}: {e}"));
    assert!(status.success(), "{command:?} failed");
}

fn target_from_cargo_env() -> build_plan::TargetInfo {
    build_plan::TargetInfo {
        triple: env::var("TARGET").expect("CARGO TARGET"),
        os: env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS"),
        arch: env::var("CARGO_CFG_TARGET_ARCH").expect("CARGO_CFG_TARGET_ARCH"),
        env: env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default(),
        host: env::var("HOST").unwrap_or_default(),
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let native = root.join("native");
    let target = target_from_cargo_env();
    let vcpkg_root = env::var("VCPKG_ROOT").ok();
    let configure = build_plan::configure_flags(&target, &native, vcpkg_root.as_deref());
    let toolchain = build_plan::toolchain_identity(|var| env::var(var).ok());

    for var in build_plan::TOOLCHAIN_ENV_VARS {
        println!("cargo:rerun-if-env-changed={var}");
    }
    if target.os == "windows" {
        println!("cargo:rerun-if-env-changed=VCPKG_ROOT");
    }

    let physx_cmake = std::fs::read(native.join("physx.cmake")).unwrap();
    let physx = prebuilt(root, "physx", &target, &configure, &toolchain, &[&physx_cmake]);
    let ffmpeg = (target.os != "windows").then(|| {
        let ffmpeg_cmake = std::fs::read(native.join("ffmpeg.cmake")).unwrap();
        prebuilt(root, "ffmpeg", &target, &configure, &toolchain, &[&ffmpeg_cmake])
    });
    let fsr3 = matches!(target.os.as_str(), "windows" | "linux").then(|| {
        let mut owned: Vec<Vec<u8>> = vec![std::fs::read(native.join("fsr3.cmake")).unwrap()];
        if target.os == "linux" {
            for rel in [
                "fsr3_posix/ffx_sdk_compat.h",
                "fsr3_posix/sc_utils.cpp",
                "fsr3_posix/sc_shims/DXBCChecksum.h",
                "fsr3_posix/sc_shims/Windows.h",
                "fsr3_posix/sc_shims/hlsl_compiler.h",
                "fsr3_posix/sc_shims/pathcch.h",
                "fsr3_posix/sc_shims/pch.hpp",
            ] {
                owned.push(std::fs::read(native.join(rel)).unwrap());
            }
            owned.push(linux_fsr3_tool_probe().into_bytes());
        }
        let refs: Vec<&[u8]> = owned.iter().map(Vec::as_slice).collect();
        prebuilt(root, "fsr3", &target, &configure, &toolchain, &refs)
    });
    let fsr3_enabled = fsr3.as_ref().is_some_and(|dir| dir.join("fsr3_enabled.txt").exists());
    println!("cargo:rerun-if-env-changed=PARAGON_REQUIRE_FSR3");
    if env::var("PARAGON_REQUIRE_FSR3").ok().as_deref() == Some("1") && !fsr3_enabled {
        panic!(
            "PARAGON_REQUIRE_FSR3=1 is set, but FSR 3.1 was not built (install Vulkan headers/SDK and glslangValidator)"
        );
    }
    let fsr3_active = fsr3_enabled.then(|| fsr3.as_deref().unwrap());

    let (build_root, build, install, lock_path) = build_plan::native_paths(root, &target);
    std::fs::create_dir_all(&build_root).unwrap();
    let _native_lock = build_plan::os_lock(&lock_path);

    let configured = build.join("native-config.txt");
    let wanted =
        build_plan::native_config_stamp(&target, &physx, ffmpeg.as_deref(), fsr3_active, &configure, &toolchain);
    if !build.join("CMakeCache.txt").exists() || std::fs::read_to_string(&configured).ok().as_deref() != Some(&*wanted)
    {
        if build.exists() {
            let _ = std::fs::remove_dir_all(&build);
        }
        let mut cmd = Command::new("cmake");
        cmd.arg("-S")
            .arg(&native)
            .arg("-B")
            .arg(&build)
            .args(&configure)
            .arg(format!("-DPHYSX_PREBUILT={}", physx.display()))
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", install.display()));
        if let Some(ffmpeg) = &ffmpeg {
            cmd.arg(format!("-DFFMPEG_PREBUILT={}", ffmpeg.display()));
        }
        if let Some(fsr3_dir) = fsr3_active {
            cmd.arg(format!("-DFSR3_PREBUILT={}", fsr3_dir.display()));
        }
        run(&mut cmd);
        std::fs::write(&configured, &wanted).expect("record what the native tree is configured with");
    }
    run(Command::new("cmake").arg("--build").arg(&build));
    run(Command::new("cmake").arg("--install").arg(&build));

    let stamp = format!(
        "checkout-{:08x}",
        build_plan::fnv(build_plan::FNV_OFFSET, root.as_os_str().as_encoded_bytes())
    );
    let stamp_path = install.join(&stamp);
    std::fs::File::create(&stamp_path)
        .and_then(|file| file.set_modified(std::time::SystemTime::UNIX_EPOCH))
        .expect("stamp the checkout this run linked");
    println!("cargo:rerun-if-changed={}", stamp_path.display());

    println!("cargo:rustc-link-search=native={}", physx.join("lib").display());
    if let Some(ffmpeg) = &ffmpeg {
        println!("cargo:rustc-link-search=native={}", ffmpeg.join("lib").display());
    }
    if let Some(fsr3_dir) = fsr3_active {
        println!("cargo:rustc-link-search=native={}", fsr3_dir.join("lib").display());
        if let Ok(vulkan_sdk) = env::var("VULKAN_SDK") {
            let lib_dir = PathBuf::from(&vulkan_sdk).join("Lib");
            if lib_dir.is_dir() {
                println!("cargo:rustc-link-search=native={}", lib_dir.display());
            }
        }
    }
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
        "avformat",
        "avcodec",
        "avutil",
    ] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    if fsr3_enabled {
        println!("cargo:rustc-link-lib=static=paragon_ffx_fsr3");
        if target.os == "windows" {
            println!("cargo:rustc-link-lib=dylib=vulkan-1");
        } else {
            println!("cargo:rustc-link-lib=dylib=vulkan");
        }
    }
    match target.os.as_str() {
        "windows" => {
            // FFmpeg's Windows dependencies.
            for lib in [
                "ole32", "advapi32", "bcrypt", "user32", "ws2_32", "secur32", "mfuuid", "strmiids", "mfplat", "mf",
            ] {
                println!("cargo:rustc-link-lib=dylib={lib}");
            }
        }
        "macos" => {
            println!("cargo:rustc-link-lib=dylib=c++");
        }
        _ => {
            println!("cargo:rustc-link-lib=dylib=stdc++");
        }
    }

    println!("cargo:rerun-if-changed={}", native.display());
}

fn linux_fsr3_tool_probe() -> String {
    let glslang = env::var_os("PATH")
        .and_then(|paths| {
            env::split_paths(&paths).find_map(|dir| {
                ["glslangValidator", "glslang"]
                    .into_iter()
                    .map(|name| dir.join(name))
                    .find(|p| p.is_file())
            })
        })
        .map_or_else(String::new, |p| p.display().to_string());
    let has_vulkan_h = env::var_os("VULKAN_SDK")
        .is_some_and(|sdk| PathBuf::from(sdk).join("include/vulkan/vulkan.h").is_file())
        || Path::new("/usr/include/vulkan/vulkan.h").is_file()
        || Path::new("/usr/local/include/vulkan/vulkan.h").is_file();
    format!("glslang={glslang}\nvulkan_h={has_vulkan_h}\n")
}

fn prebuilt(
    root: &Path,
    part: &str,
    target: &build_plan::TargetInfo,
    configure: &[String],
    toolchain: &str,
    sources: &[&[u8]],
) -> PathBuf {
    let native = root.join("native");
    let recipe = std::fs::read(native.join("prebuilt/CMakeLists.txt")).expect("native/prebuilt/CMakeLists.txt");
    let manifest = std::fs::read(native.join("vcpkg.json")).expect("native/vcpkg.json");
    let manifest_configuration =
        std::fs::read(native.join("vcpkg-configuration.json")).expect("native/vcpkg-configuration.json");
    let mut inputs: Vec<&[u8]> = vec![&manifest, &manifest_configuration, &recipe];
    inputs.extend_from_slice(sources);
    let dir = build_plan::prebuilt_dir(root, part, target, configure, toolchain, &inputs);
    let done = dir.join("done");
    if done.exists() {
        return dir;
    }
    std::fs::create_dir_all(&dir).unwrap();
    let _held = build_plan::os_lock(&dir.join("build.lock"));
    if done.exists() {
        return dir;
    }
    let build = dir.join("build");
    if build.exists() {
        let _ = std::fs::remove_dir_all(&build);
    }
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
