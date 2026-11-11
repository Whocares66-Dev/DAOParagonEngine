"""Tests of removed_citations.py: python -m unittest discover tools/chain"""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import removed_citations  # noqa: E402


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def patch(*files):
    """A unified diff: (path, [removed lines], [added lines]) per file."""
    out = []
    for path, minus, plus in files:
        out += ["--- a/%s\n" % path, "+++ b/%s\n" % path, "@@ -1 +1 @@\n"]
        out += ["-%s\n" % l for l in minus] + ["+%s\n" % l for l in plus]
    return out


class RemovedCitations(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.tree = self.tmp.name

    def test_still_cited_on_an_unchanged_line_of_the_file_passes(self):
        # The re-export citing 0x0070CAD0 goes; the doc below it, unchanged, still cites it.
        write(os.path.join(self.tree, "crates/a/src/lib.rs"), "/// The kind (0x0070CAD0, ID 16224).\npub fn kind() {}\n")
        p = patch(("crates/a/src/lib.rs", ["/// The kinds (0x0070CAD0).", "pub use core::KINDS;"], []))
        self.assertEqual(removed_citations.removed_citations(p, self.tree), [])

    def test_moved_to_another_file_in_the_patch_passes(self):
        write(os.path.join(self.tree, "crates/a/src/lib.rs"), "pub fn other() {}\n")
        write(os.path.join(self.tree, "crates/b/src/lib.rs"), "/// Moved (0x00500010).\npub fn moved() {}\n")
        p = patch(("crates/a/src/lib.rs", ["/// Moved (0x00500010).", "pub fn moved() {}"], []),
                  ("crates/b/src/lib.rs", [], ["/// Moved (0x00500010).", "pub fn moved() {}"]))
        self.assertEqual(removed_citations.removed_citations(p, self.tree), [])

    def test_gone_from_both_is_flagged(self):
        write(os.path.join(self.tree, "crates/a/src/lib.rs"), "pub fn other() {}\n")
        p = patch(("crates/a/src/lib.rs", ["/// Gone (0x00600020).", "pub fn gone() {}"], []))
        self.assertEqual(removed_citations.removed_citations(p, self.tree), [("0x00600020".upper(), "crates/a/src/lib.rs")])


if __name__ == "__main__":
    unittest.main()
