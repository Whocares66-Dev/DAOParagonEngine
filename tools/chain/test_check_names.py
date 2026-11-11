"""Tests of check_names.py over a tiny git repo and a temp address library: python -m unittest discover tools/chain"""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_names  # noqa: E402

CSV = (
    "id,kind,name,comment,gog-1.05\n"
    "1,function,ItemLocation::FindLocationFor,,0x007CA5E0\n"
    "2,function,Blend::BlendLength,,0x00500000\n"
    "3,function,LookAt::ResetToNeutral,,0x00510000\n"
    "4,function,CCCreature::Update,,0x006BE4B0\n"
    "5,function,Foo::IsModelLevelAtMost2OrNull,,0x00520000\n"
    "6,function,Foo::GetAIState,,0x00530000\n"
)


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


class CheckNames(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = os.path.join(self.tmp.name, "repo")
        os.makedirs(self.repo)
        csv = os.path.join(self.tmp.name, "addresses.csv")
        write(csv, CSV)
        os.environ["ADDRLIB_CSV"] = csv
        self.git("init", "-q")
        self.lib = os.path.join(self.repo, "crates", "x", "src", "lib.rs")
        write(self.lib, "fn old_name() {}\n/// `ItemLocation::FindLocationFor` (0x007CA5E0) old.\nfn stack_for_old() {}\n")
        self.base = self.tree()

    def git(self, *args):
        r = subprocess.run(["git", "-C", self.repo, *args], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.strip()

    def tree(self):
        self.git("add", "-A")
        return self.git("write-tree")

    def misses(self, code, path=None):
        write(path or self.lib, open(path or self.lib, encoding="utf-8").read() + code)
        return check_names.check(self.repo, self.base, self.tree())

    def test_wrong_name_listed(self):
        m = self.misses("/// `ItemLocation::FindLocationFor` (0x007CA5E0) finds.\nfn stack_for() {}\n")
        self.assertEqual(len(m), 1)
        self.assertIn("stack_for should be find_location_for (ItemLocation::FindLocationFor 0x007CA5E0)", m[0])
        self.assertTrue(m[0].startswith("NAME crates/x/src/lib.rs:5 "))

    def test_right_name(self):
        self.assertEqual(self.misses("/// ItemLocation::FindLocationFor (0x007CA5E0) finds.\nfn find_location_for() {}\n"), [])

    def test_unit_suffix(self):
        self.assertEqual(self.misses("/// **BlendLength** (0x00500000): the length.\npub fn blend_length_ms() {}\n"), [])

    def test_method_in_impl(self):
        code = "struct LookAt;\nimpl LookAt {\n    /// LookAt::ResetToNeutral (0x00510000) resets.\n    pub fn reset_to_neutral(&mut self) {}\n}\n"
        self.assertEqual(self.misses(code), [])

    def test_piece_not_checked(self):
        self.assertEqual(self.misses("/// Part of `CCCreature::Update` (0x006BE4B0): a step.\nfn anything() {}\n"), [])
        self.assertEqual(self.misses("/// A step of `CCCreature::Update` (0x006BE4B0): a step.\nfn other() {}\n"), [])

    def test_not_a_port_not_checked(self):
        self.assertEqual(self.misses("/// Finds a place, as 0x007CA5E0 does.\nfn whatever() {}\n"), [])

    def test_untouched_old_fn(self):
        self.assertEqual(self.misses("fn fresh() {}\n"), [])

    def test_test_code_skipped(self):
        code = "#[cfg(test)]\nmod tests {\n    /// ItemLocation::FindLocationFor (0x007CA5E0) t.\n    fn stack_for() {}\n}\n"
        self.assertEqual(self.misses(code), [])
        tests = os.path.join(self.repo, "crates", "x", "tests", "t.rs")
        write(tests, "")
        self.assertEqual(self.misses("/// ItemLocation::FindLocationFor (0x007CA5E0) t.\nfn bad() {}\n", tests), [])

    def test_digits_and_acronyms(self):
        self.assertEqual(self.misses("/// `IsModelLevelAtMost2OrNull` (0x00520000) x.\nfn is_model_level_at_most_2_or_null() {}\n"), [])
        self.assertEqual(self.misses("/// GetAIState (0x00530000) x.\nfn get_ai_state() {}\n"), [])
        self.assertEqual(check_names.snake("SetDesiredFacing"), "set_desired_facing")
        self.assertEqual(check_names.snake("ForScript_GetTag"), "get_tag")


if __name__ == "__main__":
    unittest.main()
