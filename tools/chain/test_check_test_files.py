"""Tests of check_test_files.py over a tiny git repo: python -m unittest discover tools/chain"""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_test_files  # noqa: E402


def write(path, text=""):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


class CheckTestFiles(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = self.tmp.name
        self.git("init", "-q")
        for p in ("crates/core/src/items.rs", "crates/core/src/effects/mod.rs", "crates/core/src/vm.rs",
                  "crates/core/tests/items.rs", "crates/core/tests/scripts.rs", "crates/core/tests/script_sweep2.rs"):
            write(os.path.join(self.repo, p))
        self.base = self.tree()

    def git(self, *args):
        r = subprocess.run(["git", "-C", self.repo, *args], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.strip()

    def tree(self):
        self.git("add", "-A")
        return self.git("write-tree")

    def misses(self, *new):
        for p in new:
            write(os.path.join(self.repo, p))
        return check_test_files.check(self.repo, self.base, self.tree())

    def test_a_batch_named_file_is_refused(self):
        m = self.misses("crates/core/tests/script_sweep_s2c.rs")
        self.assertEqual(len(m), 1)
        self.assertIn("crates/core/tests/script_sweep_s2c.rs: no module crates/core/src/script_sweep_s2c", m[0])

    def test_a_file_named_for_a_module_or_folder_passes(self):
        self.assertEqual(self.misses("crates/core/tests/effects.rs"), [])

    def test_a_new_subsystem_with_its_tests_passes(self):
        self.assertEqual(self.misses("crates/core/src/crafting.rs", "crates/core/tests/crafting.rs"), [])

    def test_a_module_with_a_home_elsewhere_is_sent_there(self):
        m = self.misses("crates/core/tests/vm.rs")
        self.assertEqual(m, ["TESTFILE crates/core/tests/vm.rs: tests for crates/core/src/vm go in "
                             "crates/core/tests/scripts.rs"])

    def test_existing_batch_named_files_and_edits_are_not_judged(self):
        write(os.path.join(self.repo, "crates/core/tests/script_sweep2.rs"), "// a new test\n")
        self.assertEqual(self.misses(), [])

    def test_a_subfolder_file_is_not_judged(self):
        self.assertEqual(self.misses("crates/core/tests/common/helpers.rs"), [])


if __name__ == "__main__":
    unittest.main()
