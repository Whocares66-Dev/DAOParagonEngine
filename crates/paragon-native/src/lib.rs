//! PhysX 5.9.1 collision/CCT queries, FFmpeg Bink decoding, and AMD FidelityFX FSR 3.1.4 upscaling
//! through `native/paragon_native.h`, and controllers through SDL 3 (`native/sdl3.cmake`).

mod collision;
mod fsr3;
pub mod gamepad;
mod video;

pub use collision::{Collision, ControllerMove, ControllerMoved, Hit, SweepHit, TreeActor, TreeObject};
pub use fsr3::{
    Fsr3Context, Fsr3CreateDesc, Fsr3DispatchDesc, Fsr3ImageDesc, Fsr3QualityMode, fsr3_is_compiled,
    fsr3_jitter_offset, fsr3_jitter_phase_count, fsr3_mip_bias, fsr3_render_resolution,
};
pub use video::{Decoded, Planes, Video, VideoInfo};

/// A failure reported by a native library.
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
#[path = "../build_plan.rs"]
mod build_plan;

#[cfg(test)]
mod build_plan_tests {
    use super::build_plan::{
        TargetInfo, configure_flags, native_config_stamp, native_paths, os_lock, pkg_config_libs, prebuilt_dir,
        toolchain_identity,
    };
    use std::path::Path;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::time::Duration;

    fn target(triple: &str, os: &str, arch: &str, env: &str, host: &str) -> TargetInfo {
        TargetInfo {
            triple: triple.to_owned(),
            os: os.to_owned(),
            arch: arch.to_owned(),
            env: env.to_owned(),
            host: host.to_owned(),
        }
    }

    #[test]
    fn macos_architectures_produce_distinct_flags_and_cache_dirs() {
        let root = Path::new("/workspace/repo");
        let native = root.join("native");
        let arm = target("aarch64-apple-darwin", "macos", "aarch64", "", "aarch64-apple-darwin");
        let x64 = target("x86_64-apple-darwin", "macos", "x86_64", "", "aarch64-apple-darwin");

        let arm_flags = configure_flags(&arm, &native, None);
        let x64_flags = configure_flags(&x64, &native, None);
        assert!(arm_flags.contains(&"-DCMAKE_OSX_ARCHITECTURES=arm64".to_owned()));
        assert!(arm_flags.contains(&"-DCMAKE_SYSTEM_PROCESSOR=arm64".to_owned()));
        assert!(x64_flags.contains(&"-DCMAKE_OSX_ARCHITECTURES=x86_64".to_owned()));
        assert!(x64_flags.contains(&"-DCMAKE_SYSTEM_PROCESSOR=x86_64".to_owned()));

        let arm_prebuilt = prebuilt_dir(root, "physx", &arm, &arm_flags, "", &[b"recipe"]);
        let x64_prebuilt = prebuilt_dir(root, "physx", &x64, &x64_flags, "", &[b"recipe"]);
        assert_ne!(arm_prebuilt, x64_prebuilt);
        assert_ne!(
            arm_prebuilt,
            prebuilt_dir(root, "physx", &arm, &arm_flags, "", &[b"changed recipe"])
        );

        let (_, arm_build, arm_install, arm_lock) = native_paths(root, &arm);
        let (_, x64_build, x64_install, x64_lock) = native_paths(root, &x64);
        assert_ne!(arm_build, x64_build);
        assert_ne!(arm_install, x64_install);
        assert_ne!(arm_lock, x64_lock);

        let arm_ffmpeg = prebuilt_dir(root, "ffmpeg", &arm, &arm_flags, "", &[b"ffmpeg"]);
        let x64_ffmpeg = prebuilt_dir(root, "ffmpeg", &x64, &x64_flags, "", &[b"ffmpeg"]);
        assert_ne!(arm_ffmpeg, x64_ffmpeg);
        assert_ne!(arm_ffmpeg, arm_prebuilt);
    }

    #[test]
    fn abi_and_toolchain_env_change_prebuilt_key_and_stamp() {
        let root = Path::new("/workspace/repo");
        let native = root.join("native");
        let gnu = target(
            "x86_64-unknown-linux-gnu",
            "linux",
            "x86_64",
            "gnu",
            "x86_64-unknown-linux-gnu",
        );
        let musl = target(
            "x86_64-unknown-linux-musl",
            "linux",
            "x86_64",
            "musl",
            "x86_64-unknown-linux-gnu",
        );

        let gnu_flags = configure_flags(&gnu, &native, None);
        let musl_flags = configure_flags(&musl, &native, None);
        let gnu_dir = prebuilt_dir(root, "physx", &gnu, &gnu_flags, "", &[b"recipe"]);
        let musl_dir = prebuilt_dir(root, "physx", &musl, &musl_flags, "", &[b"recipe"]);
        assert_ne!(gnu_dir, musl_dir);

        let tc_a = toolchain_identity(|k| (k == "CXX").then(|| "clang++".to_owned()));
        let tc_b = toolchain_identity(|k| (k == "CXX").then(|| "g++".to_owned()));
        assert_ne!(
            prebuilt_dir(root, "physx", &gnu, &gnu_flags, &tc_a, &[b"recipe"]),
            prebuilt_dir(root, "physx", &gnu, &gnu_flags, &tc_b, &[b"recipe"]),
        );
        let ffmpeg_dir = prebuilt_dir(root, "ffmpeg", &gnu, &gnu_flags, &tc_a, &[b"ffmpeg"]);
        let fsr3_dir = prebuilt_dir(root, "fsr3", &gnu, &gnu_flags, &tc_a, &[b"fsr3"]);
        assert_ne!(
            native_config_stamp(&gnu, &gnu_dir, Some(&ffmpeg_dir), Some(&fsr3_dir), &gnu_flags, &tc_a),
            native_config_stamp(&gnu, &gnu_dir, Some(&ffmpeg_dir), Some(&fsr3_dir), &gnu_flags, &tc_b),
        );
        assert_ne!(
            native_config_stamp(&gnu, &gnu_dir, Some(&ffmpeg_dir), None, &gnu_flags, &tc_a),
            native_config_stamp(&gnu, &gnu_dir, None, None, &gnu_flags, &tc_a),
        );
        assert_ne!(
            native_config_stamp(&gnu, &gnu_dir, Some(&ffmpeg_dir), Some(&fsr3_dir), &gnu_flags, &tc_a),
            native_config_stamp(&gnu, &gnu_dir, Some(&ffmpeg_dir), None, &gnu_flags, &tc_a),
        );
    }

    #[test]
    fn windows_target_selects_arch_matching_vcpkg_triplet() {
        let root = Path::new("/workspace/repo");
        let native = root.join("native");
        let x64 = target(
            "x86_64-pc-windows-msvc",
            "windows",
            "x86_64",
            "msvc",
            "x86_64-pc-windows-msvc",
        );
        let arm = target(
            "aarch64-pc-windows-msvc",
            "windows",
            "aarch64",
            "msvc",
            "x86_64-pc-windows-msvc",
        );
        let x64_flags = configure_flags(&x64, &native, Some(r"C:\vcpkg"));
        let arm_flags = configure_flags(&arm, &native, Some(r"C:\vcpkg"));
        assert!(x64_flags.contains(&"-DVCPKG_TARGET_TRIPLET=x64-windows-static-md".to_owned()));
        assert!(arm_flags.contains(&"-DVCPKG_TARGET_TRIPLET=arm64-windows-static-md".to_owned()));

        // Sibling worktrees must share the prebuilt library (dev/BUILD.md)
        // even though CMake receives checkout-specific manifest paths.
        let sibling = Path::new("/workspace/another");
        let other_flags = configure_flags(&arm, &sibling.join("native"), Some(r"C:\vcpkg"));
        assert_eq!(
            prebuilt_dir(root, "physx", &arm, &arm_flags, "", &[b"recipe"]),
            prebuilt_dir(sibling, "physx", &arm, &other_flags, "", &[b"recipe"])
        );
    }

    #[test]
    fn sdl_link_line_becomes_cargo_link_libs() {
        let mac = "Name: sdl3\nLibs: -L${libdir}  -lSDL3   -Wl,-framework,IOKit -Wl,-weak_framework,CoreHaptics -lm\nCflags: -I/x\n";
        assert_eq!(
            pkg_config_libs(mac),
            ["static=SDL3", "framework=IOKit", "framework=CoreHaptics", "dylib=m"]
        );
        assert_eq!(
            pkg_config_libs("Libs: -L${libdir} -lSDL3-static -lsetupapi\n"),
            ["static=SDL3-static", "dylib=setupapi"]
        );
        assert_eq!(
            pkg_config_libs("Libs: -lSDL3 -pthread\n"),
            ["static=SDL3", "dylib=pthread"]
        );
    }

    #[test]
    fn os_lock_serializes_concurrent_native_builds() {
        let dir = std::env::temp_dir().join(format!("paragon-native-lock-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock_path = dir.join("build.lock");

        let first = os_lock(&lock_path);
        let (sender, receiver) = mpsc::channel();
        let contender = std::thread::spawn(move || {
            sender.send(()).unwrap();
            let _second = os_lock(&lock_path);
            sender.send(()).unwrap();
        });
        receiver.recv().unwrap();
        // Keep the first guard alive for the whole check, even when the test
        // thread gets descheduled before observing the contender.
        let while_held = receiver.recv_timeout(Duration::from_millis(80));
        drop(first);
        contender.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(while_held, Err(RecvTimeoutError::Timeout));
        receiver.recv().expect("second build entered after release");
    }
}
