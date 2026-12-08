//! Builds native/ (DAOLib's core and Paragon's C ABI shim over it) with CMake
//! and links it. The tree is build/native at the workspace's root, not
//! OUT_DIR, so a `cargo clean` or another profile doesn't rerun vcpkg's
//! install (minutes). CMake, Ninja and cl come from Visual Studio's developer
//! environment: run cargo through tools/build.ps1, which imports it.
//!
//! DAOLib is pinned, as every other library is (Cargo.lock, vcpkg's baseline, PhysX's archive hash): native/daolib.rev
//! names the commit, and the build takes DAOLib's source from a worktree of exactly that commit ([`pinned_worktree`]).
//! DAOLIB_DIR overrides it, for work against unpushed DAOLib changes only (the gate and the porters' check refuse it).
//!
//! DAOLib's core and PhysX are built once per key in a folder shared by every build folder ([`prebuilt`]), which then
//! builds only the shim. Under DAOLIB_DIR the core has no pin to be named by and is built in the build folder.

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
    let pin = std::fs::read_to_string(native.join("daolib.rev"))
        .expect("native/daolib.rev: the DAOLib commit Paragon builds against")
        .trim()
        .to_owned();
    let daolib = match env::var("DAOLIB_DIR") {
        Ok(dir) => {
            println!("cargo:warning=DAOLIB_DIR overrides native/daolib.rev ({pin}): building against {dir}");
            PathBuf::from(dir)
        }
        Err(_) => pinned_worktree(root, &pin),
    };
    let configure: Vec<String> = if cfg!(target_os = "windows") {
        let vcpkg = env::var("VCPKG_ROOT").unwrap_or_else(|_| r"C:\vcpkg".into());
        // The configure line every native tree shares. The vcpkg manifest is native/'s, so the core and the shim see the
        // same DirectXTex.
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
        &daolib,
        &std::fs::read(native.join("physx.cmake")).unwrap(),
    );
    let core = env::var("DAOLIB_DIR")
        .is_err()
        .then(|| prebuilt(root, "core", &configure, &daolib, pin.as_bytes()));

    // Configured once per tree, and again when what it was configured with changes (the pin moved, an override, a
    // shared folder): else a bump would link the old core and pass.
    let configured = build.join("daolib-dir.txt");
    let core_dir = core.as_ref().map_or_default(|c| c.display().to_string());
    let wanted = format!("{}\n{core_dir}\n{}", daolib.display(), physx.display());
    if !build.join("CMakeCache.txt").exists() || std::fs::read_to_string(&configured).ok().as_deref() != Some(&*wanted)
    {
        run(Command::new("cmake")
            .arg("-S")
            .arg(&native)
            .arg("-B")
            .arg(&build)
            .args(&configure)
            .arg(format!("-DDAOLIB_DIR={}", daolib.display()))
            .arg(format!("-DDAOLIB_CORE_PREBUILT={core_dir}"))
            .arg(format!("-DPHYSX_PREBUILT={}", physx.display()))
            .arg(format!("-DCMAKE_INSTALL_PREFIX={}", install.display())));
        std::fs::write(&configured, &wanted).expect("record what the native tree is configured with");
    }
    run(Command::new("cmake").arg("--build").arg(&build));
    run(Command::new("cmake").arg("--install").arg(&build));

    // Cargo names a path package's build-script folder and fingerprint by its path relative to the workspace's root, so
    // every checkout of Paragon building into one target directory shares this script's run, and a run is fresh while
    // the paths its last output named are no newer than that output. When another checkout ran it last, those paths and
    // the link search below are that checkout's: with its sources unchanged, the run stayed fresh and this checkout
    // linked the other's install. This stamp names the checkout, as a path relative to the package, which cargo looks
    // for in the checkout it is building: missing there when another checkout ran last, so the script runs again. Dated
    // at the epoch, it never makes a run stale itself.
    let stamp = format!("checkout-{:08x}", fnv(FNV_OFFSET, root.as_os_str().as_encoded_bytes()));
    std::fs::File::create(install.join(&stamp))
        .and_then(|file| file.set_modified(std::time::SystemTime::UNIX_EPOCH))
        .expect("stamp the checkout this run linked");
    println!("cargo:rerun-if-changed=../../build/native-install/{stamp}");

    // The shared folders first: a build folder's own lib/ may still hold a core or PhysX it built before.
    for dir in core.iter().chain([&physx]) {
        println!("cargo:rustc-link-search=native={}", dir.join("lib").display());
    }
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
    ] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    if cfg!(target_os = "windows") {
        for lib in ["DirectXTex", "avformat", "avcodec", "avutil"] {
            println!("cargo:rustc-link-lib=static={lib}");
        }
        // The registry, known folders and COM, which the core and DirectXTex call; FFmpeg's randomness and sockets.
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
    if core.is_none() {
        println!("cargo:rerun-if-changed={}", daolib.join("src/dao/core").display());
    }
    println!("cargo:rerun-if-env-changed=DAOLIB_DIR");
}

/// FNV-1a's 32-bit offset basis, the hash's start.
const FNV_OFFSET: u32 = 0x811c_9dc5;
/// FNV-1a's 32-bit prime, each byte's multiplier.
const FNV_PRIME: u32 = 0x0100_0193;

/// FNV-1a over `bytes`, from `h`: a folder's or a stamp's name, not a security hash.
fn fnv(h: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(h, |h, &b| (h ^ u32::from(b)).wrapping_mul(FNV_PRIME))
}

/// An exclusive lock on `path`, held until the file is dropped. The operating system lets go of it when the process
/// ends, so a build killed mid-way leaves nothing for the next one to wait on.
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

/// A native library built once and linked by every build folder: native/prebuilt's `part`, installed in
/// `native-build/<part>-<key>` beside the repositories. The key hashes the configure line, native/prebuilt's recipe and
/// what names the part's source (the pin, physx.cmake), so a changed flag or source makes a new folder. The vcpkg
/// manifest is hashed by its contents, not by the worktree's folder that holds it: keyed by the folder, each worktree made
/// its own copy of the same library (twelve port slots, twelve cores), and the gate's prune of all but the newest three
/// took the others from under the slots that linked them. The first build to need a folder makes it under a lock and
/// writes `done` last; the others wait on the lock, then find `done`.
fn prebuilt(root: &Path, part: &str, configure: &[String], daolib: &Path, source: &[u8]) -> PathBuf {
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
        return dir; // another build made it while this one waited
    }
    let build = dir.join("build");
    run(Command::new("cmake")
        .arg("-S")
        .arg(native.join("prebuilt"))
        .arg("-B")
        .arg(&build)
        .args(configure)
        .arg(format!("-DPART={part}"))
        .arg(format!("-DDAOLIB_DIR={}", daolib.display()))
        .arg(format!("-DCMAKE_INSTALL_PREFIX={}", dir.display())));
    run(Command::new("cmake").arg("--build").arg(&build));
    run(Command::new("cmake").arg("--install").arg(&build));
    std::fs::write(&done, "").unwrap();
    dir
}

/// The DAOLib source at the pinned commit: a worktree of the one DAOLib repository Paragon builds from (`DAOLIB_REPO`,
/// else the sibling DAOLib-paragon), in a folder named by the commit (`daolib-pins/<commit>` beside the repositories),
/// made on first use and never changed after. Every Paragon worktree at the same pin reads the same folder: nobody
/// chooses a checkout or moves one, and moving DAOLib on is one gated commit to native/daolib.rev. A worktree shares the
/// repository's objects, so it is no clone. The standard forms, a git submodule or CMake's FetchContent with a pinned tag,
/// give the same guarantee with a copy per worktree or per build tree; with many worktrees turning over, this is the same
/// pin without the copies.
fn pinned_worktree(root: &Path, pin: &str) -> PathBuf {
    let projects = root.parent().unwrap();
    let repo = env::var("DAOLIB_REPO").map_or_else(
        |_| {
            ["DAOLib-paragon", "DAOLib", "daolib"]
                .into_iter()
                .map(|name| projects.join(name))
                .find(|p| p.exists())
                .unwrap_or_else(|| projects.join("DAOLib-paragon"))
        },
        PathBuf::from,
    );
    let dir = projects.join("daolib-pins").join(pin);
    if dir.join("src").exists() {
        return dir;
    }
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    // One build makes it; another started at the same time waits for it.
    let _held = os_lock(&dir.with_extension("flock"));
    if dir.join("src").exists() {
        return dir;
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .status()
            .is_ok_and(|s| s.success())
    };
    if !git(&["cat-file", "-e", &format!("{pin}^{{commit}}")]) {
        // DAOLib-paragon's origin is the DAOLib checkout, whose origin/master is DAOLib's pushed master.
        git(&[
            "fetch",
            "-q",
            "origin",
            "+refs/remotes/origin/master:refs/remotes/daolib-pushed/master",
        ]);
    }
    let made = git(&["worktree", "add", "-q", "--detach", &dir.display().to_string(), pin]);
    assert!(
        made,
        "could not make DAOLib {pin} at {} from {}: is the commit on DAOLib's pushed master?",
        dir.display(),
        repo.display()
    );
    dir
}
