#!/usr/bin/env python3
"""Install console UI assets from Ferelden on the Couch into Dragon Age: Origins override.

Extracts only the Scaleform UI assets (.gfx, .swf, .dds, _dat.xml, .tlk, .erf) needed by
Paragon's native controller support into:
    <Documents>/BioWare/Dragon Age/packages/core/override/ferelden_on_the_couch/

Windows-only ASI/DLL loader files (.dll, .asi, .exe, .ini, etc.) are intentionally skipped
because Paragon implements the controller backend natively on Windows and macOS.

Usage:
    python tools/install_controller_ui.py <path-to-archive-or-folder>
    python tools/install_controller_ui.py <path-to-archive-or-folder> --dest <override-dir>
    python tools/install_controller_ui.py --uninstall
"""

from __future__ import annotations

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

SUBFOLDER_NAME = "ferelden_on_the_couch"

# Asset extensions consumed by Paragon's Scaleform/controller UI pipeline.
ASSET_EXTENSIONS = {".gfx", ".swf", ".dds", ".tlk", ".erf"}

# Minimum markers Paragon checks to enable console UI mode.
REQUIRED_MARKERS = ("battlemenu.gfx", "radialquickbar.gfx")


def is_console_ui_asset(filename: str) -> bool:
    """Return True if filename is a console UI asset Paragon should install."""
    lower = filename.lower()
    if lower.endswith("_dat.xml"):
        return True
    return Path(lower).suffix in ASSET_EXTENSIONS


def windows_documents_dir() -> Path | None:
    """Resolve the user's Windows Documents folder via the Shell API."""
    if platform.system() != "Windows":
        return None
    try:
        import ctypes
        from ctypes import wintypes

        buf = ctypes.create_unicode_buffer(wintypes.MAX_PATH)
        # CSIDL_PERSONAL = 5 (Documents), SHGFP_TYPE_CURRENT = 0
        if ctypes.windll.shell32.SHGetFolderPathW(None, 5, None, 0, buf) == 0 and buf.value:
            return Path(buf.value)
    except Exception:
        pass
    return None


def default_override_dir() -> Path:
    """Locate the standard Dragon Age: Origins user packages/core/override directory."""
    env_docs = os.environ.get("PARAGON_DOCUMENTS")
    if env_docs:
        return Path(env_docs).expanduser() / "packages" / "core" / "override"

    docs = windows_documents_dir() or (Path.home() / "Documents")
    return docs / "BioWare" / "Dragon Age" / "packages" / "core" / "override"


def extract_archive(archive: Path, staging: Path) -> None:
    """Extract .zip (pure Python) or .7z/.rar (via 7z/7zz/bsdtar/tar) into staging."""
    suffix = archive.suffix.lower()
    if suffix == ".zip":
        with zipfile.ZipFile(archive, "r") as zf:
            zf.extractall(staging)
        return

    if suffix in {".7z", ".rar"}:
        for tool, args in (
            ("7z", ["x", "-y", f"-o{staging}", str(archive)]),
            ("7zz", ["x", "-y", f"-o{staging}", str(archive)]),
            ("bsdtar", ["-xf", str(archive), "-C", str(staging)]),
            ("tar", ["-xf", str(archive), "-C", str(staging)]),
        ):
            exe = shutil.which(tool)
            if exe:
                result = subprocess.run([exe, *args], capture_output=True, text=True)
                if result.returncode == 0:
                    return
        raise RuntimeError(
            f"Cannot extract {archive.name} automatically (no 7z/bsdtar found on PATH).\n"
            "Extract the archive manually with 7-Zip or your archive manager, then pass the "
            "extracted folder to this script."
        )

    raise RuntimeError(
        f"Unsupported file format '{archive.suffix}'. Pass a .zip/.7z/.rar archive or an extracted folder."
    )


def collect_assets(source_root: Path) -> tuple[dict[str, Path], list[str]]:
    """Walk source_root and return ({lowercase_name: path}, skipped_filenames)."""
    assets: dict[str, Path] = {}
    skipped: list[str] = []
    for path in sorted(source_root.rglob("*")):
        if not path.is_file():
            continue
        if "__macosx" in (part.lower() for part in path.parts):
            continue
        if is_console_ui_asset(path.name):
            key = path.name.lower()
            assets[key] = path
        else:
            skipped.append(path.name)
    return assets, skipped


def install_assets(source: Path, override_dir: Path, *, dry_run: bool = False) -> int:
    if not source.exists():
        print(f"error: source path not found: {source}", file=sys.stderr)
        return 1

    target_dir = override_dir / SUBFOLDER_NAME
    staging: Path | None = None
    try:
        if source.is_file():
            staging = Path(tempfile.mkdtemp(prefix="paragon-controller-ui-"))
            print(f"Extracting {source.name}...")
            extract_archive(source, staging)
            scan_root = staging
        elif source.is_dir():
            scan_root = source
        else:
            print(f"error: unsupported source path: {source}", file=sys.stderr)
            return 1

        assets, skipped = collect_assets(scan_root)
        if not assets:
            print(
                f"error: no console UI assets (.gfx, .dds, _dat.xml, .tlk) found in {source}",
                file=sys.stderr,
            )
            return 1

        missing = [marker for marker in REQUIRED_MARKERS if marker not in assets]
        if missing:
            print(
                f"error: missing required Ferelden on the Couch files: {', '.join(missing)}\n"
                "Make sure you downloaded the main Ferelden on the Couch package from Nexus Mods #7113.",
                file=sys.stderr,
            )
            return 1

        gp_movies = sum(1 for name in assets if name.startswith("gp_") and name.endswith(".gfx"))
        atlases = sum(1 for name in assets if name.endswith(".dds"))
        tlks = sum(1 for name in assets if name.endswith(".tlk"))

        print(f"Destination : {target_dir}")
        print(
            f"Assets      : {len(assets)} file(s) "
            f"({gp_movies} gp_*.gfx movies, {atlases} .dds textures, {tlks} .tlk string tables)"
        )
        if skipped:
            print(f"Skipped     : {len(skipped)} non-asset file(s) (DLL/ASI loaders, docs, configs)")

        if dry_run:
            for name in sorted(assets):
                print(f"  [dry-run] {name}")
            return 0

        target_dir.mkdir(parents=True, exist_ok=True)
        for src_path in assets.values():
            shutil.copy2(src_path, target_dir / src_path.name)

        print()
        print("Console UI assets installed successfully!")
        print("Launch Paragon and press any button on your controller to switch to the console UI.")
        return 0
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    finally:
        if staging is not None:
            shutil.rmtree(staging, ignore_errors=True)


def uninstall_assets(override_dir: Path, *, dry_run: bool = False) -> int:
    target_dir = override_dir / SUBFOLDER_NAME
    if not target_dir.exists():
        print(f"Nothing to remove: {target_dir} does not exist.")
        return 0
    if dry_run:
        print(f"[dry-run] Would remove {target_dir}")
        return 0
    shutil.rmtree(target_dir)
    print(f"Removed {target_dir}")
    return 0


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Install Ferelden on the Couch console UI assets for Paragon's native controller support."
    )
    parser.add_argument(
        "source",
        nargs="?",
        type=Path,
        help="Path to the downloaded Ferelden on the Couch archive (.zip/.7z/.rar) or extracted folder.",
    )
    parser.add_argument(
        "--dest",
        type=Path,
        default=None,
        help="Override directory (default: <Documents>/BioWare/Dragon Age/packages/core/override).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="List files that would be installed/removed without modifying disk.",
    )
    parser.add_argument(
        "--uninstall",
        action="store_true",
        help=f"Remove the {SUBFOLDER_NAME}/ folder from the override directory.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    override_dir = args.dest.expanduser() if args.dest else default_override_dir()

    if args.uninstall:
        return uninstall_assets(override_dir, dry_run=args.dry_run)

    if args.source is None:
        print(
            "error: provide the path to the Ferelden on the Couch archive or extracted folder "
            "(or pass --uninstall).",
            file=sys.stderr,
        )
        return 2

    return install_assets(args.source.expanduser(), override_dir, dry_run=args.dry_run)


if __name__ == "__main__":
    raise SystemExit(main())
