"""Tests of lint.py over tiny patches (no Ghidra): python -m unittest discover tools/chain"""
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
    def test_a_number_with_no_address_is_not_flagged(self):
        # whether it wants a name is the porter's and the reader's judgement, not a pattern's
        for literal in ("82", "0x52", "0.5", "360.0", "1e-6", "65505.0"):
            self.assertEqual(kinds(literal), [], literal)

    def test_a_number_its_cited_function_does_not_hold_is_a_false_citation(self):
        cited = PATCH.replace("    c == %s\n", "    c == %s // 0x00401000\n")
        held = lint.Consts.get
        lint.Consts.get = lambda self, addrs: {"0x00401000": {"values": [5.0]}}
        try:
            with tempfile.TemporaryDirectory() as d:
                def run(literal):
                    p = os.path.join(d, "p.diff")
                    with open(p, "w", encoding="utf-8", newline="\n") as f:
                        f.write(cited % literal)
                    return [k for _, _, k, _ in lint.lint(p)]
                self.assertEqual(run("82"), ["NUMBER-NOT-IN-FUNCTION"])
                self.assertEqual(run("5"), [])
                self.assertEqual(run("1"), [], "0 and 1 are not looked for")
        finally:
            lint.Consts.get = held

    def test_a_build_script_and_tools_are_not_judged(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "p.diff")
            with open(p, "w", encoding="utf-8", newline="\n") as f:
                f.write((PATCH % "82").replace("crates/x/src/lib.rs", "crates/x/build.rs"))
                f.write((PATCH % "82").replace("crates/x/src/lib.rs", "tools/x/src/main.rs"))
            self.assertEqual([k for _, _, k, _ in lint.lint(p, ghidra=False)], [])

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

    def test_a_script_command_by_id_is_a_source(self):
        self.assertTrue(lint.named_source("/// Script command 94.", 94, []))

    def test_a_script_command_by_name_is_a_source(self):
        self.assertTrue(lint.named_source("/// SetLocalItemProperty's id.", 94, []))

    def test_a_wrong_script_command_id_is_none(self):
        self.assertFalse(lint.named_source("/// Script command 95.", 94, []))

    def test_a_gff_field_stated_with_its_number_is_a_source(self):
        self.assertTrue(lint.named_source("/// GFF field 16303, the label.", 16303, []))

    def test_a_doc_with_no_source_is_none(self):
        self.assertFalse(lint.named_source("/// The thing's id.", 94, []))

    def test_a_column_is_no_source(self):
        self.assertFalse(lint.named_source("/// The table's column 5.", 5, []))
        self.assertEqual(const_kinds("The table's column 5.", "5"), [], "and a number with no address is not flagged")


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
        src = "#[cfg(test)]\nmod tests {\n    const ROW_A: u16 = 82;\n}\n\npub const ROW_B: u16 = 82;"
        self.assertEqual(self.kinds_in(src), [(6, "TABLE")])

    def test_code_below_a_test_only_item_is_linted(self):
        src = "#[cfg(test)]\nconst ROW_A: u16 = 82;\n\npub const ROW_B: u16 = 82;"
        self.assertEqual(self.kinds_in(src), [(4, "TABLE")])

    def test_a_tests_numbers_pass(self):
        src = "#[test]\nfn t() {\n    assert_eq!(call(647), 6);\n}"
        self.assertEqual(self.kinds_in(src), [])

    def test_a_guess_word_is_flagged_and_a_cpp_temporary_is_not(self):
        self.assertEqual(self.kinds_in("/// For now the exe's value is assumed.\npub fn f() {}"), [(1, "GUESS")])
        self.assertEqual(self.kinds_in("/// The header's temporary `Attribute<short>` is the exe's.\npub fn f() {}"), [])
        self.assertEqual(self.kinds_in("fn bare() -> Entity {\n    Entity::PLACEHOLDER\n}"), [], "Bevy's constant is an API's name")
        self.assertEqual(self.kinds_in("// A placeholder until it is read.\nfn f() {}"), [(1, "GUESS")])
        # CLAUDE.md's own marker for what cannot be read yet (dev/inferences.csv, #169) is not a guess word.
        self.assertEqual(self.kinds_in("/// The fade's length: inferred (#169).\npub fn f() {}"), [])

    def test_a_named_constant_with_no_address_is_not_flagged(self):
        src = "/// The reach.\npub const FAR: f32 = 1.5;"
        self.assertEqual(self.kinds_in(src), [])


if __name__ == "__main__":
    unittest.main()
