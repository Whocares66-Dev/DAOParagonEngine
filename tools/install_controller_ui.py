#!/usr/bin/env python3
"""Install the Xbox 360 game's own interface files for Paragon's native controller support.

Reads "DAO Xbox 360 - Original UI Resources" (Nexus Mods #7113), as its .zip or extracted, and copies the movies Paragon
opens in controller mode and the atlases they draw from into:
    <Documents>/BioWare/Dragon Age/packages/core/override/vanilla_console_ui/

The files' bytes are the console's, unchanged. Their names are not: most console files are named as a PC file with other
contents (inventory.gfx, atl_shared_dxt5_dat.xml), and an override of that name would replace the PC interface. So
<name>.gfx is installed as gp_<name>.gfx, and atl_<name> as gp_<name>. A campaign's own version of a file has the
campaign's prefix on the console already: Awakening's ep1_levelup.gfx is installed as gp_ep1_levelup.gfx.

Usage:
    python tools/install_controller_ui.py <path-to-zip-or-folder>
    python tools/install_controller_ui.py <path-to-zip-or-folder> --dest <override-dir>
    python tools/install_controller_ui.py --uninstall
"""

from __future__ import annotations

import argparse
import os
import platform
import shutil
import sys
import zipfile
from collections.abc import Callable
from pathlib import Path, PurePosixPath

SUBFOLDER_NAME = "vanilla_console_ui"
# Where this script put a mod's movies of the same names before.
OLD_SUBFOLDER_NAME = "ferelden_on_the_couch"

# Where the resources hold the main game's interface, and each campaign's own versions of some of its files, whose names
# all start with the campaign's prefix.
BASE = "base/guiexport/files/"
CAMPAIGNS = {
    f"dlc/dao_prc_{module}/core/data/guiexport/files/": prefix
    for module, prefix in {"ep_1": "ep1_", "drk": "drk_", "gib": "gib_", "lel": "lel_", "str": "str_"}.items()
}

# The console movies Paragon opens in place of the PC's (`CONSOLE_MOVIES`, crates/paragon-core/src/gui/controller.rs).
MOVIES = (
    "abilities",
    "bookback",
    "chanters",
    "characterrecord",
    "chargen",
    "container",
    "conversation",
    "crafting",
    "credits",
    "deathscreen",
    "fademap",
    "floatylayer",
    "guicommunityfeatures",
    "inventory",
    "itemupgrade",
    "journal",
    "levelup",
    "load_controller",
    "load_light",
    "load_town",
    "mainmenu",
    "map",
    "minimap",
    "notifications",
    "optionsmenu",
    "partypicker",
    "popuplayer",
    "portraits",
    "prccontentmanager",
    "saveload",
    "savescreen",
    "store",
    "tactics",
    "worldmap",
)
# The PC has no file of these names, so the main game's keep them.
HUD_MOVIES = ("battlemenu", "radialquickbar")
# The campaigns with a version of each movie the campaigns change.
CAMPAIGN_MOVIES = {
    "ep1_ gib_ str_": (
        "abilities",
        "battlemenu",
        "chargen",
        "crafting",
        "itemupgrade",
        "levelup",
        "minimap",
        "notifications",
        "portraits",
        "radialquickbar",
    ),
    "ep1_ gib_ str_ lel_ drk_": ("characterrecord", "journal"),
    "gib_ str_ lel_": ("map", "worldmap"),
}


def installed_name(resource: str) -> str | None:
    """The name a file of the resources is installed under, or None for one Paragon does not use."""
    path = resource.replace("\\", "/").lower()
    folder, slash, name = path.rpartition("/")
    folder += slash
    prefix = next((p for f, p in CAMPAIGNS.items() if folder.endswith(f)), "")
    if not prefix and not folder.endswith(BASE):
        return None
    stem, _, extension = name.rpartition(".")
    if extension == "gfx" and stem.startswith(prefix):
        movie = stem.removeprefix(prefix)
        if movie in HUD_MOVIES and not prefix:
            return name
        return f"gp_{name}" if movie in (*MOVIES, *HUD_MOVIES) else None
    if name.startswith(f"atl_{prefix}") and (extension == "xds" or name.endswith("_dat.xml")):
        return f"gp_{name.removeprefix('atl_')}"
    return None


def required_names() -> set[str]:
    """Every movie, and the atlas they all share."""
    movies = {f"gp_{stem}.gfx" for stem in MOVIES} | {f"{stem}.gfx" for stem in HUD_MOVIES}
    for prefixes, stems in CAMPAIGN_MOVIES.items():
        movies |= {f"gp_{prefix}{stem}.gfx" for prefix in prefixes.split() for stem in stems}
    return movies | {"gp_shared_dxt5_dat.xml", "gp_shared_dxt5_00.xds"}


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


def collect(resources: dict[str, Callable[[], bytes]]) -> dict[str, Callable[[], bytes]]:
    """The files to install, by the name each is installed under."""
    wanted: dict[str, Callable[[], bytes]] = {}
    for resource in sorted(resources):
        name = installed_name(resource)
        if name is not None:
            wanted[name] = resources[resource]
    return wanted


def install(resources: dict[str, Callable[[], bytes]], override_dir: Path, *, dry_run: bool) -> int:
    wanted = collect(resources)
    missing = sorted(required_names() - wanted.keys())
    if missing:
        print(
            f"error: these are not the console's interface files: no source for {', '.join(missing)}.\n"
            'Pass "DAO Xbox 360 - Original UI Resources" from Nexus Mods #7113, whole.',
            file=sys.stderr,
        )
        return 1

    target_dir = override_dir / SUBFOLDER_NAME
    movies = sum(1 for name in wanted if name.endswith(".gfx"))
    print(f"Destination : {target_dir}")
    print(f"Files       : {len(wanted)} ({movies} movies, {len(wanted) - movies} atlas files)")
    if dry_run:
        for name in sorted(wanted):
            print(f"  [dry-run] {name}")
        return 0

    # Every file is read before the first is written, so a broken archive changes nothing.
    contents = {name: read() for name, read in wanted.items()}
    target_dir.mkdir(parents=True, exist_ok=True)
    for name, data in contents.items():
        (target_dir / name).write_bytes(data)

    print()
    print("Console interface installed.")
    if (override_dir / OLD_SUBFOLDER_NAME).exists():
        print(f"Delete {override_dir / OLD_SUBFOLDER_NAME}: its movies have the same names.")
    print("Launch Paragon and press any button on your controller to switch to it.")
    return 0


def install_from(source: Path, override_dir: Path, *, dry_run: bool = False) -> int:
    if source.is_dir():
        files = {p.relative_to(source.parent).as_posix(): p.read_bytes for p in source.rglob("*") if p.is_file()}
        # The folder passed may be one inside the resources: its parents' names still say which files these are.
        return install({f"{source.resolve().parent.as_posix()}/{k}": v for k, v in files.items()}, override_dir, dry_run=dry_run)
    if zipfile.is_zipfile(source):
        with zipfile.ZipFile(source) as archive:
            files = {
                info.filename: (lambda info=info: archive.read(info)) for info in archive.infolist() if not info.is_dir()
            }
            return install(files, override_dir, dry_run=dry_run)
    print(f"error: not a .zip or a folder: {source}", file=sys.stderr)
    return 1


def uninstall(override_dir: Path, *, dry_run: bool = False) -> int:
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
        description="Install the Xbox 360 game's interface files for Paragon's native controller support."
    )
    parser.add_argument(
        "source",
        nargs="?",
        type=Path,
        help='"DAO Xbox 360 - Original UI Resources" from Nexus Mods #7113: the .zip, or the folder extracted from it.',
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
        return uninstall(override_dir, dry_run=args.dry_run)

    if args.source is None:
        print("error: provide the path to the console interface files (or pass --uninstall).", file=sys.stderr)
        return 2

    return install_from(args.source.expanduser(), override_dir, dry_run=args.dry_run)


if __name__ == "__main__":
    raise SystemExit(main())
