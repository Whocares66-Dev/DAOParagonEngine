"""Tests of tools/check_ports.py: what counts as a port, and the baseline's ratchet."""
import os
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_ports as cp  # noqa: E402


class Claims(unittest.TestCase):
    def test_opening_claims_and_citations_matching_the_rust_method_count(self):
        for doc, rust, address, exe in [
            ("`CCObject::Play` (0x0069B3D0): plays a row.", "start", 0x0069B3D0, "CCObject::Play"),
            ("Puts the party down (`CCCreature::SetLocation` 0x006B6BC0).", "set_location",
             0x006B6BC0, "CCCreature::SetLocation"),
            ("Returns a point from `CCArea::GetSafeLocation` (0x0073E370).", "get_safe_location",
             0x0073E370, "CCArea::GetSafeLocation"),
        ]:
            with self.subTest(rust=rust):
                src = f"/// {doc}\npub fn {rust}() {{}}\n"
                self.assertEqual(cp.claims_in(src, "a.rs"), [(address, exe, rust, "a.rs:2")])

    def test_parts_citations_and_tests_are_not_ports(self):
        for src in [
            "/// Part of `CCObject::Play` (0x0069B3D0): the body's half.\nfn half() {}",
            "/// Part of `CCObject::Play` (0x0069B3D0).\nfn play() {}",
            "/// The clip, as `CCObject::Play` (0x0069B3D0) finds it.\nfn clip() {}",
            "#[test]\n/// `CCObject::Play` (0x0069B3D0) plays.\nfn plays() {}",
        ]:
            with self.subTest(src=src):
                self.assertEqual(cp.claims_in(src, "a.rs"), [])

    def test_scan_excludes_test_paths_but_keeps_the_production_port(self):
        with tempfile.TemporaryDirectory() as root:
            for path in ("animation/tests.rs", "a/contract_tests/b.rs", "animation/play.rs"):
                file = Path(root, "crates/x/src", path)
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("/// `CCObject::Play` (0x0069B3D0) plays.\nfn play() {}\n", encoding="utf-8")
            self.assertEqual(cp.scan(root), {
                0x0069B3D0: [("CCObject::Play", "play", "crates/x/src/animation/play.rs:2")],
            })


class Baseline(unittest.TestCase):
    def test_duplicate_ports_can_only_decrease(self):
        for found, baseline, duplicates, stale in [
            (1, {}, 0, 0),
            (2, {}, 1, 0),
            (2, {0x10: 2}, 0, 0),
            (3, {0x10: 2}, 1, 0),
            (1, {0x10: 2}, 0, 1),
            (0, {0x10: 2}, 0, 1),
        ]:
            with self.subTest(found=found, baseline=baseline):
                ports = {0x10: [("F", f"f{i}", f"a.rs:{i}") for i in range(found)]} if found else {}
                errors, outdated = cp.judge(ports, baseline)
                self.assertEqual((len(errors), len(outdated)), (duplicates, stale))


if __name__ == "__main__":
    unittest.main()


class Parts(unittest.TestCase):
    def test_a_piece_names_its_exe_function(self):
        src = "/// Part of `CCObject::Play` (0x0069B3D0): the body's half.\nfn half() {}\n"
        self.assertEqual([(0x0069B3D0, "half", "a.rs:2")], cp.parts_in(src, "a.rs"))

    def test_a_piece_without_a_port_and_a_piece_written_twice_are_faults(self):
        ports = {0x10: [("F", "f", "a.rs:1")]}
        parts = {0x10: [("half", "a.rs:3"), ("half", "b.rs:3")], 0x20: [("lone", "c.rs:1")]}
        self.assertEqual({"0x00000010:half": 2, "0x00000020:noport": 1}, cp.part_faults(ports, parts))

    def test_the_parts_baseline_ratchets(self):
        self.assertEqual(([], []), cp.judge_parts({"k": 1}, {"k": 1}))
        self.assertEqual(1, len(cp.judge_parts({"k": 2}, {"k": 1})[0]))
        self.assertEqual(1, len(cp.judge_parts({}, {"k": 1})[1]))
