#!/usr/bin/env python3
"""Unit tests for tools/install_controller_ui.py."""

from __future__ import annotations

import re
import tempfile
import unittest
import zipfile
from pathlib import Path

import install_controller_ui as tool

ROOT = "DAO Xbox 360 - Original UI Resources/"
BASE = ROOT + "Base/guiexport/files/"
AWAKENING = ROOT + "dlc/dao_prc_ep_1/core/data/guiexport/files/"


def resources() -> dict[str, bytes]:
    """The resources cut down to a file of each kind, each holding its own path."""
    names = [BASE + f"{stem}.gfx" for stem in (*tool.MOVIES, *tool.HUD_MOVIES, "quickbar")]
    names += [BASE + n for n in ("atl_shared_dxt5_dat.xml", "atl_shared_dxt5_00.xds", "SHA256.txt")]
    folders = {prefix: folder for folder, prefix in tool.CAMPAIGNS.items()}
    for prefixes, stems in tool.CAMPAIGN_MOVIES.items():
        names += [ROOT + folders[prefix] + f"{prefix}{stem}.gfx" for prefix in prefixes.split() for stem in stems]
    names += [AWAKENING + n for n in ("ep1_skills.gfx", "_v10_credits.gfx")]
    names += [AWAKENING + n for n in ("atl_ep1_charge_dxt5_00.xds", "atl__v10_credi_dxt5_00.xds")]
    names += [ROOT + "Base/gui/files/ach_elite.xds", ROOT + "Base/guiexport/guiexport.erf"]
    return {name: name.encode() for name in names}


class InstallControllerUiTests(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.override = self.root / "override"
        self.installed = self.override / tool.SUBFOLDER_NAME

    def zip(self, files: dict[str, bytes]) -> str:
        path = self.root / "resources.zip"
        with zipfile.ZipFile(path, "w") as archive:
            for name, data in files.items():
                archive.writestr(name, data)
        return str(path)

    def names(self) -> set[str]:
        return {p.name for p in self.installed.iterdir()}

    def test_installs_unchanged_files_under_names_no_pc_file_has(self) -> None:
        self.assertEqual(tool.main([self.zip(resources()), "--dest", str(self.override)]), 0)
        self.assertEqual(self.names(), tool.required_names() | {"gp_ep1_charge_dxt5_00.xds"})
        for name, source in {
            "gp_inventory.gfx": BASE + "inventory.gfx",
            "battlemenu.gfx": BASE + "battlemenu.gfx",
            "gp_shared_dxt5_00.xds": BASE + "atl_shared_dxt5_00.xds",
            "gp_chargen.gfx": BASE + "chargen.gfx",
            "gp_ep1_chargen.gfx": AWAKENING + "ep1_chargen.gfx",
            "gp_ep1_battlemenu.gfx": AWAKENING + "ep1_battlemenu.gfx",
        }.items():
            self.assertEqual((self.installed / name).read_bytes(), source.encode())
        # The PC game loads every .xml whose name holds one of these.
        self.assertFalse([n for n in self.names() if "atl_" in n or "ats_" in n])

    def test_a_folder_installs_the_same_files(self) -> None:
        for name, data in resources().items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        self.assertEqual(tool.main([str(self.root / ROOT), "--dest", str(self.override)]), 0)
        self.assertEqual(self.names(), tool.required_names() | {"gp_ep1_charge_dxt5_00.xds"})

    def test_uninstall_removes_only_its_own_folder(self) -> None:
        self.assertEqual(tool.main([self.zip(resources()), "--dest", str(self.override)]), 0)
        (self.override / "another_mod").mkdir()
        self.assertEqual(tool.main(["--uninstall", "--dest", str(self.override)]), 0)
        self.assertEqual([p.name for p in self.override.iterdir()], ["another_mod"])

    def test_refuses_other_files_and_writes_nothing(self) -> None:
        incomplete = resources()
        del incomplete[BASE + "store.gfx"]
        for files in (incomplete, {"Ferelden/override/battlemenu.gfx": b"", "Ferelden/override/gp_store.gfx": b""}):
            self.assertEqual(tool.main([self.zip(files), "--dest", str(self.override)]), 1)
            self.assertFalse(self.override.exists())

    def test_every_movie_is_one_paragon_opens(self) -> None:
        core = Path(__file__).parent.parent / "crates/paragon-core/src/gui/controller.rs"
        table = core.read_text(encoding="utf-8").split("const CONSOLE_MOVIES", 1)[1].split("\n\n", 1)[0]
        opened = set(re.findall(r'", "(\w+)"\),|: &str = "(\w+)";', table))
        installed = {f"gp_{stem}" for stem in tool.MOVIES} | set(tool.HUD_MOVIES)
        self.assertEqual(installed, {main or second for main, second in opened})


if __name__ == "__main__":
    unittest.main()
