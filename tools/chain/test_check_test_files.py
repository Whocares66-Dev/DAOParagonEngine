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
        for p in ("crates/core/tests/scripts.rs", "crates/core/tests/script_sweep2.rs"):
            write(os.path.join(self.repo, p))
        write(os.path.join(self.repo, "crates/core/tests/items.rs"), "// CCArea::CreateObject 0x006b1c80\n")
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
        self.assertIn("crates/core/tests/script_sweep_s2c.rs: named for a batch or run", m[0])
        self.assertEqual(len(self.misses("crates/core/tests/game_5.rs")), 2, "the earlier file is still new too")

    def test_a_file_for_a_new_subject_passes(self):
        self.assertEqual(self.misses("crates/core/tests/crafting.rs"), [])

    def test_a_function_with_a_test_file_keeps_its_tests_there(self):
        write(os.path.join(self.repo, "crates/core/tests/world.rs"), "// CCArea::CreateObject 0x006B1C80\n")
        m = self.misses()
        self.assertEqual(m, ["TESTFILE crates/core/tests/world.rs: 0x006b1c80 already has its tests in "
                             "crates/core/tests/items.rs; add these there"])

    def test_edits_to_existing_files_are_not_judged(self):
        write(os.path.join(self.repo, "crates/core/tests/script_sweep2.rs"), "// a new test 0x006B1C80\n")
        self.assertEqual(self.misses(), [])

    def test_a_subfolder_file_is_not_judged(self):
        self.assertEqual(self.misses("crates/core/tests/common/helpers.rs"), [])


if __name__ == "__main__":
    unittest.main()
