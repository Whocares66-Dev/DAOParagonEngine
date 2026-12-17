"""Tests of tools/check_ports.py: what counts as a port, and the baseline's ratchet."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_ports as cp  # noqa: E402


class Claims(unittest.TestCase):
    def test_a_doc_opening_with_the_exe_function_is_its_port(self):
        src = "/// `CCObject::Play` (0x0069B3D0): plays a row.\npub fn play() {}\n"
        self.assertEqual([(0x0069B3D0, "CCObject::Play", "play", "a.rs:2")], cp.claims_in(src, "a.rs"))

    def test_a_part_or_a_mere_citation_is_not_a_port(self):
        src = (
            "/// Part of `CCObject::Play` (0x0069B3D0): the body's half.\nfn half() {}\n"
            "/// The clip, as `CCObject::Play` (0x0069B3D0) finds it.\nfn clip() {}\n"
        )
        self.assertEqual([], cp.claims_in(src, "a.rs"))

    def test_a_function_named_after_the_method_it_cites_is_its_port(self):
        src = "/// Puts the party down (`CCCreature::SetLocation` 0x006B6BC0).\nfn set_location() {}\n"
        self.assertEqual(0x006B6BC0, cp.claims_in(src, "a.rs")[0][0])

    def test_tests_are_not_ports(self):
        src = "#[test]\n/// `CCObject::Play` (0x0069B3D0) plays.\nfn plays() {}\n"
        self.assertEqual([], cp.claims_in(src, "a.rs"))
        self.assertTrue(cp.is_test_path("crates/x/src/animation/tests.rs"))
        self.assertTrue(cp.is_test_path("crates/x/src/a/contract_tests/b.rs"))
        self.assertFalse(cp.is_test_path("crates/x/src/animation/play.rs"))

    def test_snake_names_the_rust_port(self):
        self.assertEqual("set_location", cp.snake("CCCreature::SetLocation"))
        self.assertEqual("get_safe_location", cp.snake("CCArea::GetSafeLocation"))


class Baseline(unittest.TestCase):
    def ports(self, n):
        return {0x10: [("F", f"f{i}", f"a.rs:{i}") for i in range(n)]}

    def test_a_second_port_fails(self):
        errors, stale = cp.judge(self.ports(2), {})
        self.assertEqual(1, len(errors))
        self.assertEqual([], stale)

    def test_the_baseline_allows_what_it_lists_and_no_more(self):
        self.assertEqual(([], []), cp.judge(self.ports(2), {0x10: 2}))
        self.assertEqual(1, len(cp.judge(self.ports(3), {0x10: 2})[0]))

    def test_a_baseline_above_todays_count_is_stale(self):
        errors, stale = cp.judge(self.ports(1), {0x10: 2})
        self.assertEqual([], errors)
        self.assertEqual(1, len(stale))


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
