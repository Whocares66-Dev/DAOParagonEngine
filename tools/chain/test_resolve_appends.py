"""resolve_appends.py over a real cherry-pick: two batches' tests added to one source file's test module are both kept,
and two additions to its code are left for a person."""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
FILE = "crates/core/src/x.rs"
BASE = """pub fn go() -> i32 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_is_one() {
        assert_eq!(go(), 1);
    }
}
"""
TEST_OF = """
    #[test]
    fn %s() {
        assert_eq!(go(), 1);
    }
}
"""


def picked(ours, theirs):
    """(resolve_appends's exit code, the file after it) where `theirs` is cherry-picked onto `ours`, both made from BASE."""
    with tempfile.TemporaryDirectory() as d:
        def git(*args):
            return subprocess.run(("git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.autocrlf=false") + args,
                                  cwd=d, capture_output=True, text=True)

        def commit(text):
            with open(os.path.join(d, FILE), "w", newline="\n") as f:
                f.write(text)
            git("add", "-A")
            git("commit", "-q", "-m", "c")

        git("init", "-q", "-b", "main")
        os.makedirs(os.path.dirname(os.path.join(d, FILE)))
        commit(BASE)
        git("checkout", "-q", "-b", "theirs")
        commit(theirs)
        git("checkout", "-q", "main")
        commit(ours)
        git("-c", "merge.conflictStyle=diff3", "cherry-pick", "theirs")
        code = subprocess.run([sys.executable, os.path.join(HERE, "resolve_appends.py"), FILE], cwd=d, capture_output=True).returncode
        with open(os.path.join(d, FILE), newline="") as f:
            return code, f.read()


class ResolveAppends(unittest.TestCase):
    def test_two_batches_tests_in_one_files_test_module_are_both_kept(self):
        with_test = lambda name: BASE[:-2] + TEST_OF % name
        code, text = picked(with_test("ours_added"), with_test("theirs_added"))
        self.assertEqual(code, 0)
        self.assertEqual(text, BASE[:-2] + (TEST_OF % "ours_added")[:-2] + TEST_OF % "theirs_added")

    def test_duplicate_fixtures_and_production_conflicts_need_a_person(self):
        cases = {
            "duplicate test constant": BASE[:-2] + "\n    const LIST: u32 = 1;\n" + TEST_OF,
            "production functions": BASE.replace("\n#[cfg(test)]", "\npub fn %s() {}\n\n#[cfg(test)]"),
        }
        for conflict, source in cases.items():
            with self.subTest(conflict=conflict):
                code, text = picked(source % "ours_added", source % "theirs_added")
                self.assertEqual(code, 1)
                self.assertIn("<<<<<<< ", text)
                self.assertIn("ours_added", text)
                self.assertIn("theirs_added", text)


if __name__ == "__main__":
    unittest.main()
