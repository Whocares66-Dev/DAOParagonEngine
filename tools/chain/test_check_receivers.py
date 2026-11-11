"""Tests of check_receivers.py over a tiny git repo: python -m unittest discover tools/chain"""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_receivers  # noqa: E402

BASE = (
    "pub struct Functions;\n"
    "impl Functions {\n"
    "    /// ForScript_GetArea (0x00655000).\n"
    "    pub fn get_area(&self) {}\n"
    "    pub fn old_rule(&self) {}\n"
    "}\n"
    "pub struct Equipment;\n"
    "impl Equipment {\n"
    "}\n"
)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


class CheckReceivers(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = os.path.join(self.tmp.name, "repo")
        os.makedirs(self.repo)
        self.git("init", "-q")
        self.lib = os.path.join(self.repo, "crates", "x", "src", "lib.rs")
        write(self.lib, BASE)
        self.base = self.tree()

    def git(self, *args):
        r = subprocess.run(["git", "-C", self.repo, *args], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.strip()

    def tree(self):
        self.git("add", "-A")
        return self.git("write-tree")

    def misses(self, old, new):
        with open(self.lib, encoding="utf-8") as f:
            text = f.read()
        write(self.lib, text.replace(old, new, 1))
        return check_receivers.check(self.repo, self.base, self.tree())

    def test_engine_rule_on_functions_is_listed(self):
        m = self.misses("    pub fn old_rule(&self) {}\n",
                        "    pub fn old_rule(&self) {}\n"
                        "    /// `Equipment::FindLocationFor` (0x00797EC0): the slot.\n"
                        "    pub fn find_location_for(&self) {}\n")
        self.assertEqual(len(m), 1)
        self.assertIn("crates/x/src/lib.rs:7 find_location_for in impl Functions", m[0])

    def test_script_command_on_functions_passes(self):
        self.assertEqual(self.misses("    pub fn old_rule(&self) {}\n",
                                     "    pub fn old_rule(&self) {}\n"
                                     "    /// `ForScript_GetItemInEquipSlot` (0x0065A000).\n"
                                     "    pub fn get_item_in_equip_slot(&self) {}\n"), [])
        self.assertEqual(self.misses("    pub fn old_rule(&self) {}\n",
                                     "    pub fn old_rule(&self) {}\n"
                                     "    /// Script command 351: adds a follower.\n"
                                     "    pub fn add_follower(&self) {}\n"), [])

    def test_rule_on_its_own_type_passes(self):
        self.assertEqual(self.misses("impl Equipment {\n",
                                     "impl Equipment {\n"
                                     "    /// `Equipment::FindLocationFor` (0x00797EC0): the slot.\n"
                                     "    pub fn find_location_for(&self) {}\n"), [])

    def test_changed_old_fn_passes(self):
        self.assertEqual(self.misses("    pub fn old_rule(&self) {}\n", "    pub fn old_rule(&self) { let _ = 1; }\n"), [])

    def test_rename_passes(self):
        self.assertEqual(self.misses("    pub fn old_rule(&self) {}\n", "    pub fn renamed_rule(&self) {}\n"), [])

    def test_world_too(self):
        m = self.misses("pub struct Equipment;\n",
                        "pub struct World;\nimpl World {\n    pub fn tick_rule(&mut self) {}\n}\npub struct Equipment;\n")
        self.assertEqual(len(m), 1)
        self.assertIn("tick_rule in impl World", m[0])

    def test_test_code_skipped(self):
        self.assertEqual(self.misses("impl Equipment {\n}\n",
                                     "impl Equipment {\n}\n#[cfg(test)]\nmod tests {\n    impl super::Functions {\n"
                                     "        fn helper(&self) {}\n    }\n}\n"), [])


if __name__ == "__main__":
    unittest.main()
