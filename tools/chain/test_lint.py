"""Tests of lint.py over tiny patches: python -m unittest discover tools/chain"""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import lint  # noqa: E402


def flagged(body, path="crates/x/src/lib.rs"):
    """The (line, kind) of each flag over a patch that adds `body` as a new file at `path`."""
    added = body.split("\n")
    patch = "diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -0,0 +1,{n} @@\n".format(p=path, n=len(added))
    patch += "".join("+%s\n" % l for l in added)
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "p.diff")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(patch)
        return [(n, k) for _, n, k, _ in lint.lint(p)]


class Guess(unittest.TestCase):
    def test_a_guess_word_is_flagged(self):
        self.assertEqual(flagged("/// The exe's value is assumed.\npub fn f() {}"), [(1, "GUESS")])
        self.assertEqual(flagged("// A stand-in until it is read.\nfn f() {}"), [(1, "GUESS")])
        self.assertEqual(flagged("fn f() {} // TODO"), [(1, "GUESS")])

    def test_words_in_plain_use_are_not_flagged(self):
        # CLAUDE.md's own marker, and the words every past flag of which was plain use.
        self.assertEqual(flagged("/// Its caller not read."), [(1, "GUESS")])
        # An inferred mark is the admission itself, whatever words it uses (dev/inferences.csv, #169).
        self.assertEqual(flagged("/// INFERRED (#169): the test at 0x00764186 is not read."), [])
        for line in ("/// The fade's length: inferred (#169).",
                     "/// The fitted slice's bounds.", "    Entity::PLACEHOLDER", "/// For now the clip plays on.",
                     "/// The header's temporary `Attribute<short>` is the exe's."):
            self.assertEqual(flagged(line), [], line)

    def test_numbers_are_not_judged(self):
        for literal in ("82", "0x52", "0.5", "1e-6", "65505.0 // 0x00401000"):
            self.assertEqual(flagged("pub fn f(c: f32) -> bool {\n    c == %s\n}" % literal), [], literal)

    def test_test_code_is_judged_and_tools_are_not(self):
        self.assertEqual(flagged("#[cfg(test)]\nmod tests {\n    // a guess\n}"), [(3, "GUESS")])
        self.assertEqual(flagged("# a guess", "tools/x.rs"), [])
        self.assertEqual(flagged("// a guess", "crates/x/build.rs"), [])


if __name__ == "__main__":
    unittest.main()
