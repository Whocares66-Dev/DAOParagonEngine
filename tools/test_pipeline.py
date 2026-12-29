#!/usr/bin/env python3
"""Unit tests for the unified cross-platform build, packaging, PII, and release pipeline."""

from __future__ import annotations

import hashlib
import io
import os
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

TOOLS_DIR = Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import build_wasm_mod  # noqa: E402
import check_pii  # noqa: E402
import package  # noqa: E402
import release  # noqa: E402


class CheckPiiTests(unittest.TestCase):
    def test_scan_bytes_catches_utf8_and_utf16_literals(self) -> None:
        user_home = "/" + "Users/" + "secretuser"
        scanner = check_pii.PiiScanner(literals=["secretuser", user_home])
        self.assertTrue(scanner.scan_bytes(b"hello /paragon/src/main.rs\x00", "clean"))
        self.assertFalse(scanner.scan_bytes(b"prefix SecretUser suffix", "utf8-hit"))
        self.assertFalse(scanner.scan_bytes("prefix SecretUser suffix".encode("utf-16-le"), "utf16-hit"))

    def test_scan_bytes_catches_generic_unix_and_windows_paths_but_allows_placeholders(self) -> None:
        scanner = check_pii.PiiScanner(literals=[])
        mac_path = ("built at /" + "Users/" + "alice/dev/paragon").encode("ascii")
        lin_path = ("built at /" + "home/" + "bob/paragon").encode("ascii")
        win_str = "built at C:\\" + "Users\\" + "charlie\\src\\paragon"
        # Generic real-looking user paths must fail in both UTF-8 and UTF-16LE.
        self.assertFalse(scanner.scan_bytes(mac_path, "macos-path"))
        self.assertFalse(scanner.scan_bytes(lin_path, "linux-path"))
        self.assertFalse(scanner.scan_bytes(win_str.encode("ascii"), "win-path"))
        self.assertFalse(scanner.scan_bytes(win_str.encode("utf-16-le"), "win-utf16"))
        # Standard placeholders must pass.
        self.assertTrue(scanner.scan_bytes(b"/Users/Shared/game /home/runner/work C:\\Users\\Public\\docs", "ok"))
        self.assertTrue(scanner.scan_bytes(b"/Users/<user>/repo /home/build/out C:\\Users\\<username>\\", "ok2"))

    def test_scan_artifact_inspects_tar_gz_and_zip_contents(self) -> None:
        scanner = check_pii.PiiScanner(literals=["alice"])
        with tempfile.TemporaryDirectory() as tmp_str:
            tmp = Path(tmp_str)

            # Clean zip vs dirty zip
            clean_zip = tmp / "clean.zip"
            with zipfile.ZipFile(clean_zip, "w") as zf:
                zf.writestr("DAOParagon/VERSION.txt", "DAOParagon 0.2.0 (abc1234)\n")
            self.assertTrue(scanner.scan_artifact(clean_zip))

            dirty_zip = tmp / "dirty.zip"
            win_leak = ("C:\\" + "Users\\" + "alice\\repo\\main.rs").encode("utf-16-le")
            with zipfile.ZipFile(dirty_zip, "w") as zf:
                zf.writestr("DAOParagon/paragon.exe", win_leak)
            self.assertFalse(scanner.scan_artifact(dirty_zip))

            # Clean tar.gz vs dirty tar.gz
            clean_tar = tmp / "clean.tar.gz"
            with tarfile.open(clean_tar, "w:gz") as tf:
                payload = b"clean binary payload"
                info = tarfile.TarInfo("DAOParagon/paragon")
                info.size = len(payload)
                tf.addfile(info, io.BytesIO(payload))
            self.assertTrue(scanner.scan_artifact(clean_tar))

            dirty_tar = tmp / "dirty.tar.gz"
            lin_leak = ("/" + "home/" + "bob/DAOParagonEngine/crates/paragon/src/main.rs").encode("ascii")
            with tarfile.open(dirty_tar, "w:gz") as tf:
                info = tarfile.TarInfo("DAOParagon/paragon")
                info.size = len(lin_leak)
                tf.addfile(info, io.BytesIO(lin_leak))
            self.assertFalse(scanner.scan_artifact(dirty_tar))


class PackagePipelineTests(unittest.TestCase):
    def test_detect_platform_and_artifact_names(self) -> None:
        self.assertEqual(package.detect_platform("Darwin", "arm64"), ("macos", "aarch64", "arm64"))
        self.assertEqual(package.detect_platform("Darwin", "x86_64"), ("macos", "x86_64", "x86_64"))
        self.assertEqual(package.detect_platform("Linux", "x86_64"), ("linux", "x86_64", "x64"))
        self.assertEqual(package.detect_platform("Linux", "aarch64"), ("linux", "aarch64", "aarch64"))
        self.assertEqual(package.detect_platform("Windows", "AMD64"), ("windows", "x86_64", "x64"))
        self.assertEqual(package.detect_platform("Windows", "ARM64"), ("windows", "aarch64", "arm64"))

        self.assertEqual(package.expected_artifact_name("macos", "0.2.0", "arm64"), "DAOParagon-0.2.0-macos-arm64.dmg")
        self.assertEqual(package.expected_artifact_name("linux", "0.2.0", "x64"), "DAOParagon-0.2.0-linux-x64.tar.gz")
        self.assertEqual(package.expected_artifact_name("windows", "0.2.0", "x64"), "DAOParagon-0.2.0-windows-x64.zip")

        self.assertFalse(package.fsr3_required("macos"))
        self.assertTrue(package.fsr3_required("linux"))
        self.assertTrue(package.fsr3_required("windows"))

    def test_verify_release_binaries_enforces_fsr3_on_windows_and_linux(self) -> None:
        with tempfile.TemporaryDirectory() as tmp_str:
            root = Path(tmp_str)
            rel = root / "target" / "release"
            rel.mkdir(parents=True)

            # Windows without FSR3 marker fails.
            (rel / "paragon.exe").write_bytes(b"MZ stub without fsr3")
            (rel / "paragon-launcher.exe").write_bytes(b"MZ launcher")
            with mock.patch.dict(os.environ, {}, clear=False):
                os.environ.pop("CARGO_TARGET_DIR", None)
                with self.assertRaises(SystemExit):
                    package.verify_release_binaries(root, "windows")

                # Windows with FSR3 marker but missing vulkan-1.dll fails.
                (rel / "paragon.exe").write_bytes(b"MZ " + package.FSR3_BINARY_MARKER)
                with self.assertRaises(SystemExit):
                    package.verify_release_binaries(root, "windows")

                # Windows with both passes.
                (rel / "paragon.exe").write_bytes(b"MZ " + package.FSR3_BINARY_MARKER + b" Vulkan-1.DLL")
                game, launcher = package.verify_release_binaries(root, "windows")
                self.assertEqual(game.name, "paragon.exe")
                self.assertEqual(launcher.name, "paragon-launcher.exe")

            # Linux without FSR3 marker fails.
            (rel / "paragon").write_bytes(b"\x7fELF stub without fsr3")
            (rel / "paragon-launcher").write_bytes(b"\x7fELF launcher")
            with mock.patch("shutil.which", return_value=None):
                with self.assertRaises(SystemExit):
                    package.verify_release_binaries(root, "linux")
                (rel / "paragon").write_bytes(b"\x7fELF " + package.FSR3_BINARY_MARKER)
                game, launcher = package.verify_release_binaries(root, "linux")
                self.assertEqual(game.name, "paragon")
                self.assertEqual(launcher.name, "paragon-launcher")

    def test_stage_licenses_matches_arch_and_os(self) -> None:
        with tempfile.TemporaryDirectory() as tmp_str:
            base = Path(tmp_str)
            root = base / "repo"
            root.mkdir()
            (root / "LICENSE").write_text("GPL", encoding="utf-8")
            (root / "THIRD-PARTY-NOTICES.md").write_text("Notices", encoding="utf-8")
            (root / "licenses").mkdir()
            (root / "licenses" / "LGPL-2.1.txt").write_text("LGPL", encoding="utf-8")

            nb = base / "native-build"
            for rel_path in (
                "physx-x86_64-unknown-linux-gnu-1111/licenses/PhysX-Apache-2.0.txt",
                "ffmpeg-x86_64-unknown-linux-gnu-2222/licenses/FFmpeg-LGPL-2.1.txt",
                "fsr3-x86_64-unknown-linux-gnu-3333/licenses/FidelityFX-MIT.txt",
                "physx-x86_64-pc-windows-msvc-4444/licenses/PhysX-Apache-2.0.txt",
                "fsr3-x86_64-pc-windows-msvc-5555/licenses/FidelityFX-MIT.txt",
                "physx-aarch64-apple-darwin-6666/licenses/PhysX-Apache-2.0.txt",
                "ffmpeg-aarch64-apple-darwin-7777/licenses/FFmpeg-LGPL-2.1.txt",
            ):
                p = nb / rel_path
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(rel_path, encoding="utf-8")

            # Linux requires PhysX + FFmpeg + FidelityFX
            dst_linux = base / "out-linux"
            package.stage_licenses(root, dst_linux, "linux", "x86_64")
            self.assertEqual(
                sorted(p.name for p in dst_linux.iterdir()),
                ["FFmpeg-LGPL-2.1.txt", "FidelityFX-MIT.txt", "LICENSE", "PhysX-Apache-2.0.txt", "THIRD-PARTY-NOTICES.md"],
            )

            # Windows requires PhysX + FFmpeg (from licenses/LGPL-2.1.txt) + FidelityFX
            dst_win = base / "out-win"
            package.stage_licenses(root, dst_win, "windows", "x86_64")
            self.assertEqual(
                sorted(p.name for p in dst_win.iterdir()),
                ["FFmpeg-LGPL-2.1.txt", "FidelityFX-MIT.txt", "LICENSE", "PhysX-Apache-2.0.txt", "THIRD-PARTY-NOTICES.md"],
            )

            # macOS requires PhysX + FFmpeg (no FidelityFX)
            dst_mac = base / "out-mac"
            package.stage_licenses(root, dst_mac, "macos", "aarch64")
            self.assertEqual(
                sorted(p.name for p in dst_mac.iterdir()),
                ["FFmpeg-LGPL-2.1.txt", "LICENSE", "PhysX-Apache-2.0.txt", "THIRD-PARTY-NOTICES.md"],
            )

            # Wrong arch must fail cleanly instead of grabbing another arch's notice
            with self.assertRaises(SystemExit):
                package.stage_licenses(root, base / "out-arm-linux", "linux", "aarch64")

    def test_stage_bundled_mods_and_sha256(self) -> None:
        with tempfile.TemporaryDirectory() as tmp_str:
            root = Path(tmp_str) / "repo"
            mod = root / "mods" / "photocam"
            (mod / "override").mkdir(parents=True)
            (mod / "translations").mkdir(parents=True)
            (mod / "modinfo.json").write_text('{"name":"PhotoCam","image":"thumb.png"}', encoding="utf-8")
            (mod / "thumb.png").write_bytes(b"PNG")
            (mod / "Cargo.toml").write_text('[package]\nname = "photocam"\n', encoding="utf-8")
            (mod / "override" / "a.gda").write_bytes(b"GDA")
            (mod / "translations" / "en.json").write_text("{}", encoding="utf-8")

            # Missing .wasm fails when Cargo.toml is present.
            with self.assertRaises(SystemExit):
                package.stage_bundled_mods(root, Path(tmp_str) / "staged1")

            (mod / "photocam.wasm").write_bytes(b"\x00asm")
            staged = Path(tmp_str) / "staged2"
            package.stage_bundled_mods(root, staged)
            self.assertTrue((staged / "photocam" / "photocam.wasm").is_file())
            self.assertTrue((staged / "photocam" / "thumb.png").is_file())
            self.assertTrue((staged / "photocam" / "override" / "a.gda").is_file())
            self.assertTrue((staged / "photocam" / "translations" / "en.json").is_file())

            archive = Path(tmp_str) / "DAOParagon-0.2.0-windows-x64.zip"
            archive.write_bytes(b"archive-bytes")
            sha_path, sha_line = package.write_sha256(archive)
            expected = hashlib.sha256(b"archive-bytes").hexdigest()
            self.assertEqual(sha_line, f"{expected}  {archive.name}")
            self.assertEqual(sha_path.read_text(encoding="utf-8"), f"{expected}  {archive.name}\n")

    def test_remap_rustflags_includes_repo_and_cargo(self) -> None:
        root = Path("/tmp/example-repo")
        flags = build_wasm_mod.remap_rustflags(root)
        self.assertIn(f"--remap-path-prefix={root}=/paragon", flags)
        self.assertIn("=/cargo", flags)


class ReleaseHelperTests(unittest.TestCase):
    def test_parse_github_repo(self) -> None:
        self.assertEqual(
            release.parse_github_repo("git@github.com:Whocares66-Dev/DAOParagonEngine.git"),
            "Whocares66-Dev/DAOParagonEngine",
        )
        self.assertEqual(
            release.parse_github_repo("https://github.com/Whocares66-Dev/DAOParagonEngine.git"),
            "Whocares66-Dev/DAOParagonEngine",
        )
        self.assertEqual(
            release.parse_github_repo("https://github.com/Whocares66-Dev/DAOParagonEngine"),
            "Whocares66-Dev/DAOParagonEngine",
        )

    def test_extract_changelog_notes(self) -> None:
        sample = "# Changelog\n\n## 0.2.0\n- Fix FSR on Linux\n- Align pipelines\n\n## 0.1.0\n- Initial\n"
        self.assertEqual(release.extract_changelog_notes(sample, "0.2.0"), "- Fix FSR on Linux\n- Align pipelines")
        with self.assertRaises(SystemExit):
            release.extract_changelog_notes(sample, "0.3.0")


if __name__ == "__main__":
    unittest.main()
