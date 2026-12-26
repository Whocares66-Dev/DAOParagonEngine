use std::path::{Path, PathBuf};

pub(crate) const FNV_OFFSET: u32 = 0x811c_9dc5;
pub(crate) const FNV_PRIME: u32 = 0x0100_0193;

/// Toolchain environment variables that affect CMake's C++ compiler, ABI, or SDK selection.
pub(crate) const TOOLCHAIN_ENV_VARS: &[&str] = &[
    "CC",
    "CXX",
    "CFLAGS",
    "CXXFLAGS",
    "LDFLAGS",
    "CMAKE_CXX_COMPILER",
    "CMAKE_TOOLCHAIN_FILE",
    "MACOSX_DEPLOYMENT_TARGET",
    "SDKROOT",
    "VULKAN_SDK",
];

pub(crate) fn fnv(h: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(h, |h, &b| (h ^ u32::from(b)).wrapping_mul(FNV_PRIME))
}

pub(crate) struct TargetInfo {
    pub(crate) triple: String,
    pub(crate) os: String,
    pub(crate) arch: String,
    pub(crate) env: String,
    pub(crate) host: String,
}

pub(crate) fn configure_flags(target: &TargetInfo, native: &Path, vcpkg_root: Option<&str>) -> Vec<String> {
    let mut flags = vec!["-GNinja".to_owned(), "-DCMAKE_BUILD_TYPE=RelWithDebInfo".to_owned()];
    match target.os.as_str() {
        "windows" => {
            let vcpkg = vcpkg_root.unwrap_or(r"C:\vcpkg");
            let triplet = match target.arch.as_str() {
                "x86_64" => "x64-windows-static-md",
                "aarch64" => "arm64-windows-static-md",
                other => panic!("unsupported Windows target architecture for paragon-native: {other}"),
            };
            flags.push(format!(
                "-DCMAKE_TOOLCHAIN_FILE={}",
                Path::new(vcpkg).join("scripts/buildsystems/vcpkg.cmake").display()
            ));
            flags.push(format!("-DVCPKG_TARGET_TRIPLET={triplet}"));
            flags.push(format!("-DVCPKG_MANIFEST_DIR={}", native.display()));
        }
        "macos" => {
            let osx_arch = match target.arch.as_str() {
                "aarch64" => "arm64",
                "x86_64" => "x86_64",
                other => panic!("unsupported macOS target architecture for paragon-native: {other}"),
            };
            flags.push(format!("-DCMAKE_OSX_ARCHITECTURES={osx_arch}"));
            flags.push(format!("-DCMAKE_SYSTEM_PROCESSOR={osx_arch}"));
        }
        _ => {
            if !target.host.is_empty() && target.host != target.triple {
                flags.push(format!("-DCMAKE_SYSTEM_PROCESSOR={}", target.arch));
            }
        }
    }
    flags
}

pub(crate) fn toolchain_identity<F>(mut get_env: F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::new();
    for &var in TOOLCHAIN_ENV_VARS {
        if let Some(val) = get_env(var) {
            out.push_str(var);
            out.push('=');
            out.push_str(&val);
            out.push('\n');
        }
    }
    out
}

pub(crate) fn prebuilt_dir(
    root: &Path,
    part: &str,
    target: &TargetInfo,
    configure: &[String],
    toolchain: &str,
    inputs: &[&[u8]],
) -> PathBuf {
    let manifest_dir = format!("-DVCPKG_MANIFEST_DIR={}", root.join("native").display());
    let line = configure
        .iter()
        .filter(|flag| **flag != manifest_dir)
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let mut h = fnv(FNV_OFFSET, target.triple.as_bytes());
    h = fnv(h, b"\0");
    h = fnv(h, target.env.as_bytes());
    h = fnv(h, b"\0");
    h = fnv(h, line.as_bytes());
    h = fnv(h, b"\0");
    h = fnv(h, toolchain.as_bytes());
    for bytes in inputs {
        h = fnv(h, b"\0");
        h = fnv(h, bytes);
    }
    root.parent()
        .unwrap()
        .join("native-build")
        .join(format!("{part}-{}-{h:08x}", target.triple))
}

pub(crate) fn native_paths(root: &Path, target: &TargetInfo) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let build_root = root.join("build").join(&target.triple);
    let build = build_root.join("native");
    let install = build_root.join("native-install");
    let lock = build_root.join("build.lock");
    (build_root, build, install, lock)
}

pub(crate) fn native_config_stamp(
    target: &TargetInfo,
    physx: &Path,
    ffmpeg: Option<&Path>,
    fsr3: Option<&Path>,
    configure: &[String],
    toolchain: &str,
) -> String {
    let ffmpeg_line = ffmpeg.map_or_else(String::new, |p| format!("\nffmpeg={}", p.display()));
    let fsr3_line = fsr3.map_or_else(String::new, |p| format!("\nfsr3={}", p.display()));
    format!(
        "paragon_native\ntarget={}\nphysx={}{ffmpeg_line}{fsr3_line}\nflags={}\ntoolchain:\n{toolchain}",
        target.triple,
        physx.display(),
        configure.join(" "),
    )
}

/// What a static SDL links against, as `cargo:rustc-link-lib` values, from the `Libs:` line of its `sdl3.pc`.
pub(crate) fn pkg_config_libs(pc: &str) -> Vec<String> {
    let line = pc
        .lines()
        .find_map(|line| line.strip_prefix("Libs:"))
        .expect("sdl3.pc has a Libs line");
    line.split_whitespace()
        .filter(|flag| !flag.starts_with("-L"))
        .map(|flag| {
            let framework = flag
                .strip_prefix("-Wl,-framework,")
                .or_else(|| flag.strip_prefix("-Wl,-weak_framework,"));
            if let Some(name) = framework {
                format!("framework={name}")
            } else if flag == "-pthread" {
                "dylib=pthread".to_owned()
            } else if let Some(name) = flag.strip_prefix("-l") {
                let kind = if name.starts_with("SDL3") { "static" } else { "dylib" };
                format!("{kind}={name}")
            } else {
                panic!("sdl3.pc links with {flag:?}, which build.rs does not know")
            }
        })
        .collect()
}

pub(crate) fn os_lock(path: &Path) -> std::fs::File {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap();
    file.lock().unwrap();
    file
}
