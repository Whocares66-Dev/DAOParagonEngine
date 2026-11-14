"""Tests of rules.py (principle 14): python -m unittest discover tools/chain"""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules  # noqa: E402


def found(patch, before="", after=""):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "p.diff")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(patch)
        return rules.reasons("base", p, before=lambda _r, _p: before, after=lambda _p: after)


def diff(path, lines):
    return "diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -1 +1 @@\n{body}\n".format(p=path, body="\n".join(lines))


class Rules(unittest.TestCase):
    def test_plain_code_passes(self):
        self.assertEqual(found(diff("crates/core/src/a.rs", ["+fn f() {}", "-fn g() {}"])), [])

    def test_touching_the_checks_fails(self):
        for path in ("tools/chain/lint.py", "tools/chain/gate.sh", "tools/chain/rules.py", "crates/core/clippy.toml"):
            self.assertEqual(len(found(diff(path, ["+x"]))), 1, path)

    def test_adding_a_suppression_fails_and_moving_one_does_not(self):
        added = diff("crates/core/src/a.rs", ["+#[allow(clippy::needless_range_loop)]", "+fn f() {}"])
        self.assertEqual(len(found(added)), 1)
        self.assertEqual(len(found(diff("crates/core/src/a.rs", ['+#[expect(dead_code, reason = "x")]']))), 1)
        self.assertEqual(len(found(diff("crates/core/src/a.rs", ['+#[cfg_attr(test, allow(dead_code))]']))), 1)
        moved = diff("crates/core/src/a.rs", ["-#[allow(dead_code)]", "-fn f() {}"]) + \
            diff("crates/core/src/b.rs", ["+#[allow(dead_code)]", "+fn f() {}"])
        self.assertEqual(found(moved), [])
        widened = diff("crates/core/src/a.rs", ["-#[allow(dead_code)]", "+#[allow(dead_code, unused)]"])
        self.assertEqual(len(found(widened)), 1)

    def test_a_suppressions_reason_names_its_file_so_a_trains_blame_finds_the_batch(self):
        import train_pick
        reason = found(diff("crates/core/src/movement/walkgrid.rs", ["+#[allow(clippy::too_many_arguments)]"]))[0]
        self.assertIn("in crates/core/src/movement/walkgrid.rs", reason)
        log = "PASS fmt (1 s)\nFAIL no change to what counts as an error outside a rules- line (0 s)\nrules: %s\n" % reason
        rows = [["1", "b4", "c1"], ["2", "b3", "c2"]]
        files = {"c1": {"crates/core/src/movement/walkgrid.rs"}, "c2": {"crates/core/src/ai.rs"}}
        self.assertEqual(train_pick.blame(log, rows, files=lambda c: files[c]), [["1", "b4", "c1"]])

    def test_a_lints_table_change_fails_and_other_cargo_changes_do_not(self):
        cargo = diff("Cargo.toml", ["+x"])
        self.assertEqual(found(cargo, before="[workspace.lints.clippy]\nall = \"warn\"\n",
                               after="[workspace.lints.clippy]\nall = \"allow\"\n"), ["changes the lints table of Cargo.toml"])
        self.assertEqual(found(cargo, before="[lints]\nworkspace = true\n[dependencies]\na = \"1\"\n",
                               after="[lints]\nworkspace = true\n[dependencies]\na = \"2\"\n"), [])


if __name__ == "__main__":
    unittest.main()
