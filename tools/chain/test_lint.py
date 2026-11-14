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
+pub fn f(c: f32) -> bool {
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

    def test_a_number_plain_where_it_stands_passes(self):
        # doubling, a half, degrees: no magic numbers, with either sign, as an integer or a float
        for literal in ("2", "2.0", "-2.0", "0.5", "-0.5", "90", "90.0", "-180.0", "180", "360.0", "0", "1", "-1", "1.0"):
            self.assertEqual(kinds(literal), [], literal)

    def test_a_number_whose_meaning_is_not_plain_is_still_flagged(self):
        for literal in ("3", "4", "0.25", "1e-6", "0.01", "45.0", "270", "8", "65505.0", "20", "1.5", "0.05"):
            self.assertEqual(kinds(literal), ["NUMBER"], literal)

    def test_a_build_script_and_tools_are_not_judged(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "p.diff")
            with open(p, "w", encoding="utf-8", newline="\n") as f:
                f.write((PATCH % "82").replace("crates/x/src/lib.rs", "crates/x/build.rs"))
                f.write((PATCH % "82").replace("crates/x/src/lib.rs", "tools/x/src/main.rs"))
            self.assertEqual([k for _, _, k, _ in lint.lint(p, ghidra=False)], [])

    def test_the_same_number_in_hex_is_flagged(self):
        self.assertEqual(kinds("0x52"), ["NUMBER"])

    def test_zero_and_one_in_hex_pass(self):
        self.assertEqual(kinds("0x1"), [])

    def test_an_exe_address_is_a_citation_not_a_number(self):
        self.assertEqual(kinds("1 // 0x00675357"), [])


CONST = """diff --git a/crates/x/src/lib.rs b/crates/x/src/lib.rs
--- a/crates/x/src/lib.rs
+++ b/crates/x/src/lib.rs
@@ -0,0 +1,2 @@
+/// %s
+pub const X: i32 = %s;
"""


def const_kinds(doc, literal):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "p.diff")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(CONST % (doc, literal))
        return [k for _, _, k, _ in lint.lint(p, ghidra=False)]


class NamedSources(unittest.TestCase):
    def setUp(self):
        self._cmds = lint._COMMANDS
        lint._COMMANDS = {94: "SetLocalItemProperty"}

    def tearDown(self):
        lint._COMMANDS = self._cmds

    def test_a_script_command_by_id_passes(self):
        self.assertEqual(const_kinds("Script command 94.", "94"), [])

    def test_a_script_command_by_name_passes(self):
        self.assertEqual(const_kinds("SetLocalItemProperty's id.", "94"), [])

    def test_a_wrong_script_command_id_fails(self):
        self.assertEqual(const_kinds("Script command 95.", "94"), ["NUMBER"])

    def test_a_gff_field_stated_with_its_number_passes(self):
        self.assertEqual(const_kinds("GFF field 16303, the label.", "16303"), [])

    def test_a_named_constant_without_a_source_fails(self):
        self.assertEqual(const_kinds("The thing's id.", "94"), ["NUMBER"])

    def test_a_column_is_no_source(self):
        self.assertEqual(const_kinds("The table's column 5.", "5"), ["NUMBER"])


class TestRegion(unittest.TestCase):
    """The lint's test code is the #[test] and #[cfg(test)] items, brace to brace, in the patched tree."""

    def kinds_in(self, source):
        lines = source.split("\n")
        diff = ("diff --git a/crates/x/src/lib.rs b/crates/x/src/lib.rs\n--- a/crates/x/src/lib.rs\n"
                "+++ b/crates/x/src/lib.rs\n@@ -0,0 +1,%d @@\n" % len(lines)) + "".join("+%s\n" % l for l in lines)
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "crates", "x", "src"))
            with open(os.path.join(d, "crates", "x", "src", "lib.rs"), "w", encoding="utf-8", newline="\n") as f:
                f.write(source + "\n")
            p = os.path.join(d, "p.diff")
            with open(p, "w", encoding="utf-8", newline="\n") as f:
                f.write(diff)
            return [(n, k) for _, n, k, _ in lint.lint(p, tree=d, ghidra=False)]

    def test_code_after_a_test_module_is_linted(self):
        src = "#[cfg(test)]\nmod tests {\n    fn t() -> u16 { 82 }\n}\n\npub fn f(c: u16) -> bool {\n    c == 82\n}"
        self.assertEqual(self.kinds_in(src), [(7, "NUMBER")])

    def test_code_below_a_test_only_item_is_linted(self):
        src = "#[cfg(test)]\nfn helper() -> u16 { 82 }\n\npub fn f(c: u16) -> bool {\n    c == 82\n}"
        self.assertEqual(self.kinds_in(src), [(5, "NUMBER")])

    def test_a_tests_numbers_pass(self):
        src = "#[test]\nfn t() {\n    assert_eq!(call(647), 6);\n}"
        self.assertEqual(self.kinds_in(src), [])

    def test_a_guess_word_is_flagged_and_a_cpp_temporary_is_not(self):
        self.assertEqual(self.kinds_in("/// For now the exe's value is assumed.\npub fn f() {}"), [(1, "GUESS")])
        self.assertEqual(self.kinds_in("/// The header's temporary `Attribute<short>` is the exe's.\npub fn f() {}"), [])

    def test_game_code_needs_the_games_source_for_a_number(self):
        src = "/// The reach.\npub const FAR: f32 = 1.5;"
        self.assertEqual(self.kinds_in(src), [(2, "NUMBER")])


if __name__ == "__main__":
    unittest.main()
