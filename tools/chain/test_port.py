"""Tests of port.py's and packet.py's own rules: where a Rust file's tests begin, which fn holds a citation, and which
answers are sent back."""
import unittest

import packet
import port

RUST = """/// `Thing::Go` (0x00401000).
pub fn go(x: i32) -> i32 {
    if x > LIMIT {
        return 1;
    }
    0
}

const LIMIT: i32 = 4; // 0x00401010

#[cfg(test)]
mod tests {
    #[test]
    fn go_stops_at_the_limit() {}
}
"""


class Rules(unittest.TestCase):
    def test_a_files_tests_are_its_last_top_level_test_item(self):
        code, tests = port.split_tests(RUST)
        self.assertTrue(code.endswith("// 0x00401010\n\n"))
        self.assertTrue(tests.startswith("#[cfg(test)]\nmod tests {"))
        self.assertEqual(port.split_tests("fn a() {}\n"), ("fn a() {}\n", ""))

    def test_a_citation_in_a_doc_or_a_body_gives_the_whole_fn_and_one_outside_gives_none(self):
        lines = RUST.splitlines()
        self.assertEqual(packet.enclosing_fn(lines, 0), (0, 6))   # in the doc: the fn below, doc included
        self.assertEqual(packet.enclosing_fn(lines, 3), (0, 6))   # in the body
        self.assertIsNone(packet.enclosing_fn(lines, 8))          # the const after the fn

    def test_a_citation_in_a_file_of_comments_only_is_in_no_fn(self):
        self.assertIsNone(packet.enclosing_fn(["//! Cites 0x007FB570.", "//! And 0x007CAB80."], 0))
        self.assertIsNone(packet.enclosing_fn(["fn a() {", "}", "// after 0x007FB570"], 2))

    def test_an_answer_that_says_it_did_not_read_is_caught(self):
        for said in ("I did not read the rest of the load path", "slot +0x1cc, which I did not resolve", "unverified",
                     "so I have not confirmed", "I did not check whether any shipped file has that"):
            self.assertTrue(port.NOT_READ.search(said), said)
        self.assertIsNone(port.NOT_READ.search("the exe reads the stack size and Paragon does the same"))

    def test_an_x87_line_whose_destination_ghidra_does_not_print_is_marked(self):
        shown = packet.strip("007e6ac3: FMUL ST1\n007e6acd: FMUL float ptr [ESI + 0x46c]\n0081143f: FSUB ST0,ST1\n007e6ad3: FADDP")
        self.assertEqual([("not shown" in l) for l in shown.splitlines()], [True, False, False, False])

    def test_a_failed_link_or_build_script_is_the_builds_own_fault_and_a_type_error_is_not(self):
        self.assertTrue(port.ENVIRONMENT.search("error: linking with `rust-lld.exe` failed: exit code: 1"))
        self.assertTrue(port.ENVIRONMENT.search("error: failed to run custom build command for `daolib-sys v0.1.0`"))
        self.assertIsNone(port.ENVIRONMENT.search("error[E0308]: mismatched types\n  --> crates/core/src/x.rs:3:5"))

    def test_a_commit_subject_is_the_agents_line_only_in_the_form_asked_for(self):
        fallback = "its contract pinned by tests; the code already matched"
        good = {"commit": "A resize keeps live rows and fills new ones from the preset (0x007AF2E0)."}
        self.assertEqual(port.subject("PartyTactics::ResizeEntries", "0x007AF2E0", good, fallback),
                         "PartyTactics::ResizeEntries 0x007AF2E0: A resize keeps live rows and fills new ones from the preset (0x007AF2E0)")
        again = {"commit": "F 0x1: Tests pin its name, the same each call"}  # the function given a second time
        self.assertEqual(port.subject("F", "0x1", again, fallback), "F 0x1: Tests pin its name, the same each call")
        for bad in ("I added seven ResizeEntries tests to the mod tests", "", "x" * (port.SUBJECT + 1), "Tests for my port of the resize"):
            self.assertTrue(port.subject("F", "0x1", {"commit": bad}, fallback).endswith(": " + fallback), bad)

    def test_a_commit_body_is_the_contract_and_what_was_left(self):
        a = {"commit": "", "contract": [{"behaviour": "A count of zero\n  clears the rows.", "test": "t"}],
             "left": [{"address": "0x007AF300", "reason": "the allocator's own bookkeeping"}]}
        self.assertEqual(port.message("F", "0x1", a, "ported").splitlines(),
                         ["F 0x1: ported", "", "Contract:", "- A count of zero clears the rows.", "", "Left unported:",
                          "- 0x007AF300: the allocator's own bookkeeping"])

    def test_the_files_of_a_diff(self):
        self.assertEqual(port.files_of("diff --git a/crates/core/src/x.rs b/crates/core/src/x.rs\n+a\n"), ["crates/core/src/x.rs"])


if __name__ == "__main__":
    unittest.main()
