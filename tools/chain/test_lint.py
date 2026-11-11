"""Tests of lint.py's NUMBER rule over a tiny patch (no Ghidra): python -m unittest discover tools/chain"""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import lint  # noqa: E402

PATCH = """diff --git a/crates/x/src/lib.rs b/crates/x/src/lib.rs
--- a/crates/x/src/lib.rs
+++ b/crates/x/src/lib.rs
@@ -0,0 +1,3 @@
+pub fn f(c: u16) -> bool {
+    c == %s
+}
"""


def kinds(literal):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "p.diff")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(PATCH % literal)
        return [k for _, _, k, _ in lint.lint(p, ghidra=False)]


class Numbers(unittest.TestCase):
    def test_a_bare_decimal_is_flagged(self):
        self.assertEqual(kinds("82"), ["NUMBER"])

    def test_the_same_number_in_hex_is_flagged(self):
        self.assertEqual(kinds("0x52"), ["NUMBER"])

    def test_zero_and_one_in_hex_pass(self):
        self.assertEqual(kinds("0x1"), [])

    def test_an_exe_address_is_a_citation_not_a_number(self):
        self.assertEqual(kinds("1 // 0x00675357"), [])


if __name__ == "__main__":
    unittest.main()
