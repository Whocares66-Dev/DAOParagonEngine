#!/usr/bin/env python3
"""Unified cross-platform release packager for DAOParagonEngine (Windows, macOS, Linux).

All build, verification, mod/license staging, PII auditing, and checksum logic is shared
across platforms; only archive/bundle assembly diverges where the OS requires it:
  - macOS:   DAOParagon.app + DAOParagonLauncher.app + DAOParagon-<label>-macos-<arch>.dmg
  - Linux:   DAOParagon-<label>-linux-<arch>.tar.gz
  - Windows: DAOParagon-<label>-windows-<arch>.zip

Usage:
  python3 tools/package.py [--out <dir>] [--version <label>] [--no-build] [--app-only]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path
from typing import Sequence

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import build_wasm_mod  # noqa: E402
import check_pii  # noqa: E402

WORKSPACE_VERSION_RE = re.compile(r'(?m)^version\s*=\s*"([^"]+)"')
FSR3_BINARY_MARKER = b"ffxFsr3UpscalerContextCreate failed with code "
MACOS_SYSTEM_DYLIB_RE = re.compile(r"^(/System/Library/|/usr/lib/|@)")


def detect_platform(
    system: str | None = None,
    machine: str | None = None,
) -> tuple[str, str, str]:
    """Return (os_name, rust_arch, pkg_arch) for the current (or specified) host."""
    sys_name = (system or platform.system()).lower()
    mach = (machine or platform.machine()).lower()

    if sys_name == "darwin":
        os_name = "macos"
    elif sys_name == "linux":
        os_name = "linux"
    elif sys_name == "windows":
        os_name = "windows"
    else:
        raise SystemExit(f"error: unsupported OS for packaging: {sys_name}")

    if mach in ("x86_64", "amd64"):
        rust_arch = "x86_64"
    elif mach in ("arm64", "aarch64"):
        rust_arch = "aarch64"
    else:
        rust_arch = mach

    if os_name == "macos":
        pkg_arch = "arm64" if rust_arch == "aarch64" else rust_arch
    elif os_name == "linux":
        pkg_arch = "x64" if rust_arch == "x86_64" else rust_arch
    else:
        pkg_arch = "x64" if rust_arch == "x86_64" else ("arm64" if rust_arch == "aarch64" else rust_arch)

    return os_name, rust_arch, pkg_arch


def fsr3_required(os_name: str) -> bool:
    """Windows and Linux ship native Vulkan FSR 3.1; macOS uses MetalFX."""
    return os_name in ("linux", "windows")


def expected_artifact_name(os_name: str, label: str, pkg_arch: str) -> str:
    if os_name == "macos":
        return f"DAOParagon-{label}-macos-{pkg_arch}.dmg"
    if os_name == "linux":
        return f"DAOParagon-{label}-linux-{pkg_arch}.tar.gz"
    if os_name == "windows":
        return f"DAOParagon-{label}-windows-{pkg_arch}.zip"
    raise ValueError(f"unsupported os_name: {os_name}")


def read_workspace_version(root: Path) -> str:
    text = (root / "Cargo.toml").read_text(encoding="utf-8")
    m = WORKSPACE_VERSION_RE.search(text)
    if not m:
        raise SystemExit("error: cannot read workspace version from Cargo.toml")
    return m.group(1)


def git_short_hash(root: Path, fallback: str) -> str:
    res = check_pii.git(root, "rev-parse", "--short", "HEAD")
    short = res.stdout.strip() if res.returncode == 0 and res.stdout.strip() else fallback
    dirty = check_pii.git(root, "status", "--porcelain", "--untracked-files=no")
    if dirty.returncode == 0 and dirty.stdout.strip():
        short = f"{short}-dirty"
    return short


def run_cargo(
    root: Path,
    os_name: str,
    cargo_args: Sequence[str],
    env_overrides: dict[str, str] | None = None,
    *,
    no_sccache: bool = False,
) -> None:
    if os_name == "windows":
        env = os.environ.copy()
        if env_overrides:
            env.update(env_overrides)
        if no_sccache:
            # Release builds with long --remap-path-prefix flags hit Windows' CreateProcess limit under sccache.
            env["PARAGON_NO_SCCACHE"] = "1"
        pwsh = shutil.which("pwsh") or shutil.which("powershell") or "pwsh"
        cmd = [pwsh, "-NoProfile", "-File", str(SCRIPT_DIR / "build.ps1"), *cargo_args]
    else:
        env = build_wasm_mod.cargo_env(env_overrides)
        cmd = ["cargo", *cargo_args]

    res = subprocess.run(cmd, cwd=str(root), env=env)
    if res.returncode != 0:
        raise SystemExit(f"error: cargo {' '.join(cargo_args)} failed (exit {res.returncode})")


def check_fsr3_prereqs(os_name: str) -> None:
    if os_name == "linux":
        missing: list[str] = []
        if not (shutil.which("glslangValidator") or shutil.which("glslang")):
            missing.append("glslangValidator (Debian/Ubuntu: glslang-tools)")
        vulkan_sdk = os.environ.get("VULKAN_SDK", "")
        has_vulkan = bool(vulkan_sdk and (Path(vulkan_sdk) / "include" / "vulkan" / "vulkan.h").is_file())
        if not has_vulkan:
            has_vulkan = (
                Path("/usr/include/vulkan/vulkan.h").is_file() or Path("/usr/local/include/vulkan/vulkan.h").is_file()
            )
        if not has_vulkan and shutil.which("pkg-config"):
            has_vulkan = subprocess.run(["pkg-config", "--exists", "vulkan"], capture_output=True).returncode == 0
        if not has_vulkan:
            missing.append("Vulkan headers (Debian/Ubuntu: libvulkan-dev)")
        if missing:
            lines = ["error: missing prerequisites for Linux FSR 3.1 upscaling:"]
            lines.extend(f"  - {item}" for item in missing)
            lines.append("Install them before packaging (e.g.: sudo apt install libvulkan-dev glslang-tools).")
            raise SystemExit("\n".join(lines))
    elif os_name == "windows":
        vulkan_sdk = os.environ.get("VULKAN_SDK", "")
        has_vulkan = bool(
            vulkan_sdk
            and (
                (Path(vulkan_sdk) / "Include" / "vulkan" / "vulkan.h").is_file()
                or (Path(vulkan_sdk) / "include" / "vulkan" / "vulkan.h").is_file()
            )
        )
        if not has_vulkan:
            raise SystemExit(
                "error: missing prerequisites for Windows FSR 3.1 upscaling:\n"
                "  - Vulkan SDK (VULKAN_SDK must point to an install containing Include\\vulkan\\vulkan.h)\n"
                "Install the LunarG Vulkan SDK and restart the shell before packaging."
            )


def build_release(root: Path, os_name: str) -> None:
    check_fsr3_prereqs(os_name)
    build_wasm_mod.ensure_wasm_target()

    print(f"Building {os_name} release binaries (paragon + paragon-launcher) with scrubbed paths...")
    remap = build_wasm_mod.remap_rustflags(root)
    prev_rustflags = os.environ.get("RUSTFLAGS", "").strip()
    rustflags = f"{prev_rustflags} {remap}".strip() if prev_rustflags else remap

    env_overrides: dict[str, str] = {
        "CARGO_INCREMENTAL": "0",
        "RUSTFLAGS": rustflags,
    }
    if fsr3_required(os_name):
        env_overrides["PARAGON_REQUIRE_FSR3"] = "1"

    run_cargo(root, os_name, ["build", "--release", "-p", "paragon"], env_overrides, no_sccache=True)
    run_cargo(root, os_name, ["build", "--release", "-p", "paragon-launcher"], env_overrides, no_sccache=True)

    print("Building bundled WASM mods with scrubbed paths...")
    build_wasm_mod.build_all_mods(root)


def release_binary_paths(root: Path, os_name: str) -> tuple[Path, Path]:
    target_root = Path(os.environ["CARGO_TARGET_DIR"]) if os.environ.get("CARGO_TARGET_DIR") else (root / "target")
    ext = ".exe" if os_name == "windows" else ""
    return (
        target_root / "release" / f"paragon{ext}",
        target_root / "release" / f"paragon-launcher{ext}",
    )


def verify_release_binaries(root: Path, os_name: str) -> tuple[Path, Path]:
    game_bin, launcher_bin = release_binary_paths(root, os_name)
    for binary in (game_bin, launcher_bin):
        if not binary.is_file():
            raise SystemExit(f"error: missing release binary: {binary} (run without --no-build)")

    if os_name == "macos":
        for binary in (launcher_bin, game_bin):
            res = subprocess.run(["otool", "-L", str(binary)], capture_output=True, text=True, check=True)
            bad = []
            for line in res.stdout.splitlines()[1:]:
                parts = line.strip().split()
                if parts and not MACOS_SYSTEM_DYLIB_RE.match(parts[0]):
                    bad.append(parts[0])
            if bad:
                raise SystemExit(
                    f"error: {binary} links non-system dynamic libraries:\n" + "\n".join(f"  {d}" for d in bad)
                )
    elif fsr3_required(os_name):
        raw = game_bin.read_bytes()
        if FSR3_BINARY_MARKER not in raw:
            hint = (
                "Install libvulkan-dev and glslang-tools"
                if os_name == "linux"
                else "Install the Vulkan SDK (VULKAN_SDK)"
            )
            raise SystemExit(
                f"error: {game_bin} was built without FSR 3.1 support (PARAGON_HAS_FSR3=0).\n"
                f"{hint} and rebuild without --no-build."
            )
        if os_name == "linux" and shutil.which("readelf"):
            res = subprocess.run(["readelf", "-d", str(game_bin)], capture_output=True, text=True)
            if res.returncode != 0 or "libvulkan.so" not in res.stdout:
                raise SystemExit(f"error: {game_bin} is not linked against libvulkan.so (expected for FSR 3.1).")
        elif os_name == "windows":
            if b"vulkan-1.dll" not in raw.lower():
                raise SystemExit(f"error: {game_bin} does not reference vulkan-1.dll (expected for FSR 3.1).")

    return game_bin, launcher_bin


def stage_bundled_mods(root: Path, dest_mods_dir: Path) -> None:
    mods_src = root / "mods"
    if not mods_src.is_dir():
        return
    for mod_dir in sorted(mods_src.iterdir()):
        manifest = mod_dir / "modinfo.json"
        if not (mod_dir.is_dir() and manifest.is_file()):
            continue
        dst = dest_mods_dir / mod_dir.name
        dst.mkdir(parents=True, exist_ok=True)
        shutil.copy2(manifest, dst / "modinfo.json")

        wasms = sorted(p for p in mod_dir.glob("*.wasm") if p.is_file())
        if (mod_dir / "Cargo.toml").is_file() and not wasms:
            raise SystemExit(
                f"error: missing compiled .wasm for mod '{mod_dir.name}' "
                f"(run without --no-build or build bundled mods first)"
            )
        for wasm in wasms:
            shutil.copy2(wasm, dst / wasm.name)

        try:
            meta = json.loads(manifest.read_text(encoding="utf-8"))
        except Exception:
            meta = {}
        image_rel = meta.get("image") if isinstance(meta, dict) else None
        if isinstance(image_rel, str) and image_rel:
            img_src = mod_dir / image_rel
            if img_src.is_file():
                img_dst = dst / image_rel
                img_dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(img_src, img_dst)

        for subdir in ("override", "translations"):
            src_sub = mod_dir / subdir
            if src_sub.is_dir():
                shutil.copytree(src_sub, dst / subdir, dirs_exist_ok=True)


def find_prebuilt_notice(
    native_build: Path,
    part: str,
    rust_arch: str,
    os_name: str,
    notice_name: str,
) -> Path | None:
    if not native_build.is_dir():
        return None
    os_token = {"macos": "darwin", "linux": "linux", "windows": "windows"}[os_name]
    pattern = f"{part}-{rust_arch}-*{os_token}*/licenses/{notice_name}"
    matches = [p for p in native_build.glob(pattern) if p.is_file()]
    if not matches:
        return None
    matches.sort(key=lambda p: p.stat().st_mtime, reverse=True)
    return matches[0]


def stage_licenses(root: Path, dest_licenses_dir: Path, os_name: str, rust_arch: str) -> None:
    dest_licenses_dir.mkdir(parents=True, exist_ok=True)
    shutil.copy2(root / "LICENSE", dest_licenses_dir / "LICENSE")
    shutil.copy2(root / "THIRD-PARTY-NOTICES.md", dest_licenses_dir / "THIRD-PARTY-NOTICES.md")

    native_build = root.parent / "native-build"

    # PhysX notice (all platforms build PhysX via native/physx.cmake).
    physx_notice = find_prebuilt_notice(native_build, "physx", rust_arch, os_name, "PhysX-Apache-2.0.txt")
    if physx_notice is None:
        raise SystemExit(
            f"error: PhysX-Apache-2.0.txt not found under {native_build} for {rust_arch}/{os_name}"
        )
    shutil.copy2(physx_notice, dest_licenses_dir / "PhysX-Apache-2.0.txt")

    # FFmpeg notice (vcpkg builds FFmpeg on Windows so notice lives in repo licenses/; Unix uses native/ffmpeg.cmake).
    if os_name == "windows":
        ffmpeg_notice = root / "licenses" / "LGPL-2.1.txt"
    else:
        ffmpeg_notice = find_prebuilt_notice(native_build, "ffmpeg", rust_arch, os_name, "FFmpeg-LGPL-2.1.txt")
    if ffmpeg_notice is None or not ffmpeg_notice.is_file():
        raise SystemExit(
            f"error: FFmpeg-LGPL-2.1.txt not found for {rust_arch}/{os_name} (checked {native_build})"
        )
    shutil.copy2(ffmpeg_notice, dest_licenses_dir / "FFmpeg-LGPL-2.1.txt")

    # FidelityFX FSR 3.1 notice (required on Windows and Linux).
    if fsr3_required(os_name):
        ffx_notice = find_prebuilt_notice(native_build, "fsr3", rust_arch, os_name, "FidelityFX-MIT.txt")
        if ffx_notice is None:
            hint = (
                "install libvulkan-dev and glslang-tools for FSR 3.1"
                if os_name == "linux"
                else "is the Vulkan SDK installed?"
            )
            raise SystemExit(
                f"error: FidelityFX-MIT.txt not found under {native_build} for {rust_arch}/{os_name} ({hint})"
            )
        shutil.copy2(ffx_notice, dest_licenses_dir / "FidelityFX-MIT.txt")


def write_version_and_readme(stage_dir: Path, version: str, git_hash: str, os_name: str, pkg_arch: str) -> None:
    (stage_dir / "VERSION.txt").write_bytes(f"DAOParagon {version} ({git_hash})\n".encode("utf-8"))

    if os_name == "linux":
        glibc = "2.35"
        res = subprocess.run(["ldd", "--version"], capture_output=True, text=True)
        if res.returncode == 0 and res.stdout:
            first_line = res.stdout.splitlines()[0].strip()
            if first_line:
                glibc = first_line.split()[-1]
        readme = (
            f"DAOParagonEngine {version} (Linux {pkg_arch})\n\n"
            "Requirements:\n"
            "  - A legally owned copy of Dragon Age: Origins (GOG, Steam or EA App)\n"
            f"  - 64-bit Linux with glibc {glibc} or newer\n"
            "  - A Vulkan-capable GPU and its driver\n\n"
            "Running:\n"
            "  - ./paragon starts the game. It finds the game in Steam's libraries,\n"
            "    ~/Games/Heroic/Dragon Age Origins and ~/Games/Dragon Age Origins.\n"
            "  - ./paragon-launcher chooses another game folder and changes display settings.\n\n"
            "Saves and mods are in ~/Documents/BioWare/Dragon Age.\n\n"
            "To send a log with a report:  ./paragon > paragon.log 2>&1\n\n"
            "License and third-party attributions are in Licenses/.\n"
            "Source and issues: https://github.com/Whocares66-Dev/DAOParagonEngine\n"
        )
    elif os_name == "windows":
        readme = (
            f"DAOParagonEngine {version} (Windows {pkg_arch})\n"
            "======================================\n\n"
            "Requirements:\n"
            "  - A legally owned copy of Dragon Age: Origins (GOG, Steam, or EA App)\n"
            "  - 64-bit Windows 10/11 with a Vulkan-capable GPU\n\n"
            "Running:\n"
            "  - Launch paragon.exe directly. Paragon auto-detects standard GOG, Steam, and\n"
            "    EA App installs and shares Documents\\BioWare\\Dragon Age\\ saves and mods.\n"
            "  - Launch paragon-launcher.exe whenever you want to pick a custom install path\n"
            "    or adjust display/graphics/audio settings before starting the game.\n\n"
            "Notes:\n"
            "  - Unsigned open-source binaries may trigger Windows SmartScreen on first run\n"
            '    ("More info" -> "Run anyway").\n'
            "  - License and third-party attributions are in the Licenses\\ folder.\n"
            "  - Source and issue tracker: https://github.com/Whocares66-Dev/DAOParagonEngine\n"
        )
    else:
        return

    (stage_dir / "README.txt").write_bytes(readme.encode("utf-8"))


def write_sha256(archive_path: Path) -> tuple[Path, str]:
    h = hashlib.sha256()
    with archive_path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    digest = h.hexdigest()
    sha_path = Path(f"{archive_path}.sha256")
    line = f"{digest}  {archive_path.name}\n"
    sha_path.write_bytes(line.encode("utf-8"))
    return sha_path, line.strip()


def audit_and_finalize(archive_path: Path, scanner: check_pii.PiiScanner) -> Path:
    if not scanner.scan_artifact(archive_path):
        archive_path.unlink(missing_ok=True)
        raise SystemExit(f"error: PII check failed for {archive_path}; removed archive.")
    sha_path, sha_line = write_sha256(archive_path)
    size_mb = archive_path.stat().st_size / (1024 * 1024)
    print(f"Built archive: {archive_path} ({size_mb:.1f} MB)")
    print(f"SHA-256: {sha_line}")
    return sha_path


# --- macOS packaging ---------------------------------------------------------


def _build_macos_app_bundle(
    root: Path,
    app_dir: Path,
    bin_path: Path,
    exec_name: str,
    bundle_id: str,
    bundle_name: str,
    display_name: str,
    icon_src: Path,
    crop_side: int,
    bundle_mods: bool,
    version: str,
    git_hash: str,
    rust_arch: str,
    scanner: check_pii.PiiScanner,
) -> None:
    if app_dir.exists():
        shutil.rmtree(app_dir)
    macos_dir = app_dir / "Contents" / "MacOS"
    res_dir = app_dir / "Contents" / "Resources"
    macos_dir.mkdir(parents=True, exist_ok=True)
    res_dir.mkdir(parents=True, exist_ok=True)

    dst_bin = macos_dir / exec_name
    shutil.copy2(bin_path, dst_bin)
    dst_bin.chmod(dst_bin.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    subprocess.run(["strip", "-x", str(dst_bin)], check=True)

    icon_plist_entry = ""
    if icon_src.is_file() and shutil.which("sips") and shutil.which("iconutil"):
        with tempfile.TemporaryDirectory(prefix="paragon-icon-") as icon_tmp_str:
            icon_tmp = Path(icon_tmp_str)
            iconset = icon_tmp / "AppIcon.iconset"
            square = icon_tmp / "square.png"
            iconset.mkdir()
            if crop_side > 0:
                subprocess.run(
                    ["sips", "-c", str(crop_side), str(crop_side), str(icon_src), "--out", str(square)],
                    stdout=subprocess.DEVNULL,
                    check=True,
                )
            else:
                shutil.copy2(icon_src, square)
            for sz in (16, 32, 128, 256):
                sz2 = sz * 2
                subprocess.run(
                    ["sips", "-z", str(sz), str(sz), str(square), "--out", str(iconset / f"icon_{sz}x{sz}.png")],
                    stdout=subprocess.DEVNULL,
                    check=True,
                )
                subprocess.run(
                    ["sips", "-z", str(sz2), str(sz2), str(square), "--out", str(iconset / f"icon_{sz}x{sz}@2x.png")],
                    stdout=subprocess.DEVNULL,
                    check=True,
                )
            subprocess.run(
                ["sips", "-z", "512", "512", str(square), "--out", str(iconset / "icon_512x512.png")],
                stdout=subprocess.DEVNULL,
                check=True,
            )
            subprocess.run(
                ["iconutil", "-c", "icns", str(iconset), "-o", str(res_dir / "AppIcon.icns")],
                check=True,
            )
            icon_plist_entry = "    <key>CFBundleIconFile</key>\n    <string>AppIcon</string>\n"

    stage_licenses(root, res_dir / "Licenses", "macos", rust_arch)

    plist = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
        '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        '<plist version="1.0">\n'
        "<dict>\n"
        "    <key>CFBundleDevelopmentRegion</key>\n"
        "    <string>en</string>\n"
        "    <key>CFBundleDisplayName</key>\n"
        f"    <string>{display_name}</string>\n"
        "    <key>CFBundleExecutable</key>\n"
        f"    <string>{exec_name}</string>\n"
        "    <key>CFBundleIdentifier</key>\n"
        f"    <string>{bundle_id}</string>\n"
        "    <key>CFBundleInfoDictionaryVersion</key>\n"
        "    <string>6.0</string>\n"
        "    <key>CFBundleName</key>\n"
        f"    <string>{bundle_name}</string>\n"
        "    <key>CFBundlePackageType</key>\n"
        "    <string>APPL</string>\n"
        "    <key>CFBundleShortVersionString</key>\n"
        f"    <string>{version}</string>\n"
        "    <key>CFBundleVersion</key>\n"
        f"    <string>{git_hash}</string>\n"
        f"{icon_plist_entry}"
        "    <key>LSMinimumSystemVersion</key>\n"
        "    <string>13.0</string>\n"
        "    <key>NSHighResolutionCapable</key>\n"
        "    <true/>\n"
        "    <key>NSSupportsAutomaticGraphicsSwitching</key>\n"
        "    <false/>\n"
        "</dict>\n"
        "</plist>\n"
    )
    (app_dir / "Contents" / "Info.plist").write_bytes(plist.encode("utf-8"))

    if bundle_mods:
        stage_bundled_mods(root, res_dir / "mods")

    sign_id = os.environ.get("MACOS_SIGN_IDENTITY", "")
    if sign_id:
        print(f"Developer ID signing {app_dir} with {sign_id}...")
        subprocess.run(
            ["codesign", "--force", "--deep", "--options", "runtime", "--timestamp", "--sign", sign_id, str(app_dir)],
            check=True,
        )
    else:
        print(f"Ad-hoc signing {app_dir}...")
        subprocess.run(["codesign", "--force", "--deep", "--sign", "-", str(app_dir)], check=True)

    if not scanner.scan_artifact(app_dir):
        raise SystemExit(f"error: PII check failed for {app_dir}")
    print(f"Built app bundle: {app_dir}")


def package_macos(
    root: Path,
    game_bin: Path,
    launcher_bin: Path,
    out_dir: Path,
    version: str,
    git_hash: str,
    label: str,
    rust_arch: str,
    pkg_arch: str,
    make_dmg: bool,
    scanner: check_pii.PiiScanner,
) -> Path | None:
    app_dir = out_dir / "DAOParagon.app"
    launcher_app_dir = out_dir / "DAOParagonLauncher.app"

    _build_macos_app_bundle(
        root,
        app_dir,
        game_bin,
        "paragon",
        "dev.whocares66.paragon",
        "DAOParagon",
        "DAOParagon",
        root / "crates" / "paragon" / "assets" / "paragon_icon.png",
        0,
        True,
        version,
        git_hash,
        rust_arch,
        scanner,
    )
    _build_macos_app_bundle(
        root,
        launcher_app_dir,
        launcher_bin,
        "paragon-launcher",
        "dev.whocares66.paragon-launcher",
        "DAOParagonLauncher",
        "DAOParagonLauncher",
        root / "crates" / "paragon-launcher" / "assets" / "orzammar.png",
        700,
        False,
        version,
        git_hash,
        rust_arch,
        scanner,
    )

    if not make_dmg:
        return None

    dmg_path = out_dir / expected_artifact_name("macos", label, pkg_arch)
    sha_path = Path(f"{dmg_path}.sha256")
    dmg_path.unlink(missing_ok=True)
    sha_path.unlink(missing_ok=True)

    with tempfile.TemporaryDirectory(prefix="paragon-dmg-") as dmg_stage_str:
        dmg_stage = Path(dmg_stage_str)
        shutil.copytree(app_dir, dmg_stage / "DAOParagon.app", symlinks=True)
        shutil.copytree(launcher_app_dir, dmg_stage / "DAOParagonLauncher.app", symlinks=True)
        os.symlink("/Applications", dmg_stage / "Applications")

        print(f"Creating disk image: {dmg_path}...")
        subprocess.run(
            [
                "hdiutil",
                "create",
                "-volname",
                "DAOParagon",
                "-srcfolder",
                str(dmg_stage),
                "-ov",
                "-format",
                "UDZO",
                str(dmg_path),
            ],
            stdout=subprocess.DEVNULL,
            check=True,
        )

    sign_id = os.environ.get("MACOS_SIGN_IDENTITY", "")
    notary_profile = os.environ.get("MACOS_NOTARY_PROFILE", "")
    if sign_id:
        print(f"Signing disk image with {sign_id}...")
        subprocess.run(["codesign", "--force", "--timestamp", "--sign", sign_id, str(dmg_path)], check=True)
        if notary_profile:
            print(f"Submitting disk image for Apple notarization (profile: {notary_profile})...")
            subprocess.run(
                ["xcrun", "notarytool", "submit", str(dmg_path), "--keychain-profile", notary_profile, "--wait"],
                check=True,
            )
            subprocess.run(["xcrun", "stapler", "staple", str(dmg_path)], check=True)

    if shutil.which("xattr"):
        subprocess.run(["xattr", "-c", str(dmg_path)], stderr=subprocess.DEVNULL, check=False)

    audit_and_finalize(dmg_path, scanner)
    return dmg_path


# --- Flat archive packaging (Linux & Windows) --------------------------------


def _populate_flat_stage(
    root: Path,
    stage: Path,
    os_name: str,
    git_hash: str,
    label: str,
    rust_arch: str,
    pkg_arch: str,
    scanner: check_pii.PiiScanner,
) -> None:
    stage_bundled_mods(root, stage / "mods")
    stage_licenses(root, stage / "Licenses", os_name, rust_arch)
    write_version_and_readme(stage, label, git_hash, os_name, pkg_arch)
    if not scanner.scan_artifact(stage):
        raise SystemExit(f"error: PII check failed for staged {os_name} package: {stage}")


def package_flat_archive(
    root: Path,
    os_name: str,
    game_bin: Path,
    launcher_bin: Path,
    out_dir: Path,
    git_hash: str,
    label: str,
    rust_arch: str,
    pkg_arch: str,
    scanner: check_pii.PiiScanner,
) -> Path:
    archive_name = expected_artifact_name(os_name, label, pkg_arch)
    archive_path = out_dir / archive_name
    Path(f"{archive_path}.sha256").unlink(missing_ok=True)
    archive_path.unlink(missing_ok=True)

    with tempfile.TemporaryDirectory(prefix=f"paragon-{os_name}-stage-") as work_str:
        work = Path(work_str)
        if os_name == "linux":
            top_dir_name = archive_name[:-7]  # strip .tar.gz
            stage = work / top_dir_name
            stage.mkdir(parents=True)
            for src, name in ((game_bin, "paragon"), (launcher_bin, "paragon-launcher")):
                dst = stage / name
                subprocess.run(["strip", "--strip-unneeded", "-o", str(dst), str(src)], check=True)
                dst.chmod(dst.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
            _populate_flat_stage(root, stage, os_name, git_hash, label, rust_arch, pkg_arch, scanner)
            print(f"Creating archive: {archive_path}...")
            subprocess.run(
                [
                    "tar",
                    "--owner=0",
                    "--group=0",
                    "--numeric-owner",
                    "--sort=name",
                    "-czf",
                    str(archive_path),
                    "-C",
                    str(work),
                    top_dir_name,
                ],
                check=True,
            )
        else:
            stage = work
            shutil.copy2(game_bin, stage / "paragon.exe")
            shutil.copy2(launcher_bin, stage / "paragon-launcher.exe")
            _populate_flat_stage(root, stage, os_name, git_hash, label, rust_arch, pkg_arch, scanner)
            print(f"Creating archive: {archive_path}...")
            with zipfile.ZipFile(archive_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
                for file_path in sorted(p for p in stage.rglob("*") if p.is_file()):
                    zf.write(file_path, file_path.relative_to(stage).as_posix())

    audit_and_finalize(archive_path, scanner)
    return archive_path


# --- CLI ---------------------------------------------------------------------


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Package DAOParagonEngine release artifacts for the current OS (Windows, macOS, or Linux)."
    )
    parser.add_argument(
        "--out",
        default="",
        help="Output directory (default: <repo>/dist)",
    )
    parser.add_argument(
        "--version",
        default="",
        help="Override version label used in the archive filename (defaults to Cargo.toml version)",
    )
    parser.add_argument(
        "--no-build",
        action="store_true",
        help="Reuse existing target/release binaries and built WASM mods",
    )
    parser.add_argument(
        "--app-only",
        action="store_true",
        help="macOS only: create .app bundles without building the .dmg",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    root = check_pii.repo_root()
    os_name, rust_arch, pkg_arch = detect_platform()

    if args.app_only and os_name != "macos":
        raise SystemExit("error: --app-only is only supported on macOS")

    version = read_workspace_version(root)
    git_hash = git_short_hash(root, version)

    if args.out:
        out_dir = Path(args.out)
        if not out_dir.is_absolute():
            out_dir = (Path.cwd() / out_dir).resolve()
    else:
        out_dir = root / "dist"

    label = args.version or version

    if not args.no_build:
        build_release(root, os_name)

    game_bin, launcher_bin = verify_release_binaries(root, os_name)
    out_dir.mkdir(parents=True, exist_ok=True)
    scanner = check_pii.PiiScanner()

    if os_name == "macos":
        package_macos(
            root,
            game_bin,
            launcher_bin,
            out_dir,
            version,
            git_hash,
            label,
            rust_arch,
            pkg_arch,
            not args.app_only,
            scanner,
        )
    else:
        package_flat_archive(
            root,
            os_name,
            game_bin,
            launcher_bin,
            out_dir,
            git_hash,
            label,
            rust_arch,
            pkg_arch,
            scanner,
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
