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

    def test_a_new_file_under_tests_is_refused(self):
        m = self.misses("crates/core/tests/crafting.rs")
        self.assertEqual(len(m), 1)
        self.assertIn("crates/core/tests/crafting.rs: a port's tests go in the `#[cfg(test)] mod tests`", m[0])
        self.assertIn("report it (BLOCKED)", m[0], "a cross-subsystem rule with no file is reported, not dropped")

    def test_a_new_file_in_a_subfolder_is_refused(self):
        self.assertEqual(len(self.misses("crates/core/tests/world/pool.rs")), 1)

    def test_edits_to_existing_files_pass(self):
        write(os.path.join(self.repo, "crates/core/tests/script_sweep2.rs"), "// a new test\n")
        self.assertEqual(self.misses(), [])

    def test_unit_tests_in_a_source_file_pass(self):
        self.assertEqual(self.misses("crates/core/src/items.rs"), [])


if __name__ == "__main__":
    unittest.main()
