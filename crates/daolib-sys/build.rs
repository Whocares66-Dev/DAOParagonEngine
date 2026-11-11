//! Builds native/ (DAOLib's core and Paragon's C ABI shim over it) with CMake
//! and links it. The tree is build/native at the workspace's root, not
//! OUT_DIR, so a `cargo clean` or another profile doesn't rerun vcpkg's
//! install (minutes). CMake, Ninja and cl come from Visual Studio's developer
//! environment: run cargo through tools/build.ps1, which imports it.
//!
//! DAOLib is pinned, as every other library is (Cargo.lock, vcpkg's baseline, PhysX's archive hash): native/daolib.rev
//! names the commit, and the build takes DAOLib's source from a worktree of exactly that commit ([`pinned_worktree`]).
//! DAOLIB_DIR overrides it, for work against unpushed DAOLib changes only (the gate and the porters' check refuse it).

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
    let vcpkg = env::var("VCPKG_ROOT").unwrap_or_else(|_| r"C:\vcpkg".into());

    // Configured once per tree, and again when the DAOLib it was configured with changes (the pin moved, an override):
    // else a bump would link the old core and pass.
    let configured = build.join("daolib-dir.txt");
    let wanted = daolib.display().to_string();
    if !build.join("CMakeCache.txt").exists() || std::fs::read_to_string(&configured).ok().as_deref() != Some(&*wanted)
    {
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
        std::fs::write(&configured, &wanted).expect("record the DAOLib the native tree is configured with");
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

/// The DAOLib source at the pinned commit: a worktree of the one DAOLib repository Paragon builds from (`DAOLIB_REPO`,
/// else the sibling DAOLib-paragon), in a folder named by the commit (`daolib-pins/<commit>` beside the repositories),
/// made on first use and never changed after. Every Paragon worktree at the same pin reads the same folder: nobody
/// chooses a checkout or moves one, and moving DAOLib on is one gated commit to native/daolib.rev. A worktree shares the
/// repository's objects, so it is no clone. The standard forms, a git submodule or CMake's FetchContent with a pinned tag,
/// give the same guarantee with a copy per worktree or per build tree; with many worktrees turning over, this is the same
/// pin without the copies.
fn pinned_worktree(root: &Path, pin: &str) -> PathBuf {
    let projects = root.parent().unwrap();
    let repo = env::var("DAOLIB_REPO")
        .map(PathBuf::from)
        .unwrap_or_else(|_| projects.join("DAOLib-paragon"));
    let dir = projects.join("daolib-pins").join(pin);
    if dir.join("src").exists() {
        return dir;
    }
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    // One build makes it; another started at the same time waits for it, looking again each second.
    let lock = dir.with_extension("lock");
    while std::fs::create_dir(&lock).is_err() {
        if dir.join("src").exists() {
            return dir;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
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
    let _ = std::fs::remove_dir(&lock);
    assert!(
        made,
        "could not make DAOLib {pin} at {} from {}: is the commit on DAOLib's pushed master?",
        dir.display(),
        repo.display()
    );
    dir
}
