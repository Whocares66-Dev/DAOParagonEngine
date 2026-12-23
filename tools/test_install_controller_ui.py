#!/usr/bin/env python3
"""Unit tests for tools/install_controller_ui.py."""

from __future__ import annotations

import tempfile
import unittest
import zipfile
from pathlib import Path

import install_controller_ui as tool


class InstallControllerUiTests(unittest.TestCase):
    def test_install_from_zip_filters_dlls_and_uninstalls(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            archive = root / "ferelden_on_the_couch.zip"
            override = root / "override"

            with zipfile.ZipFile(archive, "w") as zf:
                zf.writestr("Ferelden/override/battlemenu.gfx", b"CFX_BM")
                zf.writestr("Ferelden/override/radialquickbar.gfx", b"CFX_RQ")
                zf.writestr("Ferelden/override/gp_inventory.gfx", b"CFX_INV")
                zf.writestr("Ferelden/override/atl_daogp_dxt5_00.dds", b"DDS ")
                zf.writestr("Ferelden/override/atl_daogp_dxt5_dat.xml", b"<atlas/>")
                zf.writestr("Ferelden/override/daogamepad_en-us.tlk", b"TLK ")
                zf.writestr("Ferelden/bin_ship/dinput8.dll", b"MZ")
                zf.writestr("Ferelden/bin_ship/DAOGamepad.asi", b"MZ")
                zf.writestr("Ferelden/README.txt", b"docs")
                zf.writestr("__MACOSX/._battlemenu.gfx", b"junk")

            rc = tool.main([str(archive), "--dest", str(override)])
            self.assertEqual(rc, 0)

            installed = override / tool.SUBFOLDER_NAME
            names = sorted(p.name for p in installed.iterdir())
            self.assertEqual(
                names,
                [
                    "atl_daogp_dxt5_00.dds",
                    "atl_daogp_dxt5_dat.xml",
                    "battlemenu.gfx",
                    "daogamepad_en-us.tlk",
                    "gp_inventory.gfx",
                    "radialquickbar.gfx",
                ],
            )

            rc = tool.main(["--uninstall", "--dest", str(override)])
            self.assertEqual(rc, 0)
            self.assertFalse(installed.exists())

    def test_rejects_archive_missing_required_markers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "incomplete"
            src.mkdir()
            (src / "gp_inventory.gfx").write_bytes(b"CFX")
            rc = tool.main([str(src), "--dest", str(root / "override")])
            self.assertEqual(rc, 1)


if __name__ == "__main__":
    unittest.main()
