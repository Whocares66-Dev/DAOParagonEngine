"""Tests of gate_record.py (the READY record a porter's check leaves) and of `chain.py read`'s cap and refusal (no Ghidra,
no agents, no network): python -m unittest discover tools/chain"""
import argparse
import os
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import chain  # noqa: E402
import extras  # noqa: E402
import gate_record as gr  # noqa: E402


def patch(*cited):
    body = "".join("+    // 0x%08X\n" % a for a in cited)
    return "diff --git a/crates/x/src/a.rs b/crates/x/src/a.rs\n--- a/crates/x/src/a.rs\n+++ b/crates/x/src/a.rs\n@@ -1 +1 @@\n" + body


class Record(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.wt = self.tmp.name
        subprocess.run(["git", "-C", self.wt, "init", "-q"], check=True)
        p = mock.patch.object(gr, "functions_of", lambda addrs: {})
        p.start()
        self.addCleanup(p.stop)

    def run_check(self, p, result="ALL PASS", commit="abc123"):
        return gr.update(p, self.wt, commit, result)

    def test_only_added_lines_under_crates_and_native_count(self):
        other = patch(0x500000).replace("crates/x", "docs/x")
        self.assertEqual(gr.cited_in_patch(other), set())
        self.assertEqual(gr.cited_in_patch(patch(0x500010) + "-    // 0x00600000\n"), {"0x00500010"})

    def test_a_citation_dropped_since_an_earlier_check_is_recorded_with_commit_and_result(self):
        self.run_check(patch(0x500010, 0x600020))
        text = self.run_check(patch(0x500010), result="SOME FAILED", commit="def456")
        self.assertIn("commit: def456", text)
        self.assertIn("result: SOME FAILED", text)
        self.assertIn("citations dropped since an earlier check:\n  0x00600020", text)
        self.assertNotIn("0x00500010\n", text.split("dropped")[1])
        with open(os.path.join(self.wt, gr.RECORD), encoding="utf-8") as f:
            self.assertEqual(f.read().rstrip("\n"), text)

    def test_nothing_dropped_says_none_and_a_recited_address_is_not_dropped(self):
        self.run_check(patch(0x500010))
        self.assertIn("(none)", self.run_check(patch(0x500010)))
        self.run_check(patch())
        self.assertIn("0x00500010", self.run_check(patch()))
        self.assertIn("(none)", self.run_check(patch(0x500010)))

    def test_a_missing_state_file_on_a_later_run_is_said(self):
        self.assertNotIn("missing", self.run_check(patch(0x500010)))  # the first run has no state, and that is right
        os.remove(os.path.join(self.wt, gr.STATE))
        self.assertIn("%s was missing" % gr.STATE, self.run_check(patch(0x500010)))

    def test_the_two_files_are_excluded_from_git(self):
        self.run_check(patch(0x500010))
        status = subprocess.run(["git", "-C", self.wt, "status", "--porcelain"], capture_output=True, text=True).stdout
        self.assertEqual(status, "")

    def test_the_same_function_still_cited_is_noted(self):
        with mock.patch.object(gr, "functions_of", lambda addrs: {a: "0x00500000" for a in addrs}):
            self.run_check(patch(0x500010))
            text = self.run_check(patch(0x500020))
        self.assertIn("0x00500010 (its function 0x00500000 is still cited)", text)


class ReadCap(unittest.TestCase):
    def read(self, addrs, tag="t1"):
        return chain.cmd_read(argparse.Namespace(addrs=addrs, tag=tag))

    def test_past_the_cap_it_refuses_before_any_run_and_points_to_both_exits(self):
        addrs = ["0x%08X" % (0x500000 + 0x10 * i) for i in range(extras.READ_CAP + 1)]
        with mock.patch.object(chain, "cmd_sweep") as sweep, mock.patch.object(chain, "cmd_run") as run:
            with self.assertRaises(SystemExit) as e:
                self.read(addrs)
        sweep.assert_not_called()
        run.assert_not_called()
        msg = str(e.exception)
        self.assertIn("the cap is %d" % extras.READ_CAP, msg)
        self.assertIn("chain.py release t1 --fn %s" % addrs[-1], msg)

    def test_within_the_cap_it_sweeps_and_runs_past_the_checkpoint(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ, {"CHAIN_RUNS": d, "CHAIN_CACHE": d}), \
                mock.patch.object(chain, "CACHE", d), mock.patch.object(chain, "cmd_sweep") as sweep, \
                mock.patch.object(chain, "cmd_run") as run, \
                mock.patch.object(extras, "reconciled", side_effect=[False, True]):
            self.read(["0x00500000"])
        listing = sweep.call_args[0][0].from_file
        self.assertTrue(listing.endswith("addresses.txt"))
        ra = run.call_args[0][0]
        self.assertTrue(ra.past_checkpoint)
        self.assertIsNone(ra.budget)

    def test_a_function_that_stays_unread_exits_with_the_release_command(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.dict(os.environ, {"CHAIN_RUNS": d, "CHAIN_CACHE": d}), \
                mock.patch.object(chain, "CACHE", d), mock.patch.object(chain, "cmd_sweep"), mock.patch.object(chain, "cmd_run"):
            with self.assertRaises(SystemExit) as e:
                self.read(["0x00500000"])
        self.assertEqual(e.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
