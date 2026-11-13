"""Tests for watchdog.py: when the keeper's loop restarts the port run. Run: python -m unittest test_watchdog (in tools/chain)."""
import os
import unittest

import watchdog as wd

HERE = os.path.dirname(os.path.abspath(__file__))
FAULT = ["batch b1: 5 functions, 5 commits, 12.0 min", "STOPPED: the build fails by itself, not by the batch's code, in x:"]
LIMIT = ["STOPPED: a usage limit was hit; run the same command again to go on"]
DONE = ["0x00401000 changed  agreed=True 3.0 agent-min $1.00", "batch b9: 5 functions, 5 commits, 14.0 min"]


class Decide(unittest.TestCase):
    def test_a_fault_restarts_once(self):
        # No restart yet: the fault restarts the run.
        self.assertEqual(wd.decide(FAULT, False, 100, None, 50, 200)[0], "restart")
        # Restarted at 300, something finished at 400, then the fault again: restart.
        self.assertEqual(wd.decide(FAULT, False, 500, 300, 400, 600)[0], "restart")

    def test_a_fault_after_a_restart_that_finished_nothing_waits(self):
        self.assertEqual(wd.decide(FAULT, False, 500, 300, 200, 600),
                         ("wait", "the last restart finished nothing: waiting for the keeper"))

    def test_a_done_list_is_left(self):
        self.assertIsNone(wd.decide(DONE, False, 100, 50, 90, 10_000))

    def test_a_running_run_is_left(self):
        self.assertIsNone(wd.decide(FAULT, True, 100, None, 50, 10_000))

    def test_a_pair_with_no_write_for_forty_minutes_is_reported_not_restarted(self):
        now = 10_000
        pairs = [("pair-1", "b1-x", now - 60), ("pair-4", "b4-y", now - wd.STALL - 1)]
        action, why = wd.decide(DONE, True, now, None, None, now, pairs)
        self.assertEqual(action, "wait")
        self.assertIn("pair-4 (b4-y", why)
        self.assertNotIn("pair-1", why)
        self.assertIsNone(wd.decide(DONE, True, now, None, None, now, pairs[:1]))

    def test_a_usage_limit_waits_its_half_hour(self):
        self.assertIsNone(wd.decide(LIMIT, False, 1000, None, None, 1000 + wd.LIMIT_WAIT))
        self.assertEqual(wd.decide(LIMIT, False, 1000, None, None, 1001 + wd.LIMIT_WAIT)[0], "restart")

    def test_only_the_lines_after_the_last_restart_count(self):
        lines = FAULT + ["=== RESTART 19:40 ==="] + DONE
        self.assertIsNone(wd.decide(wd.after_mark(lines), False, 100, 50, 90, 10_000))
        self.assertEqual(wd.after_mark(DONE), DONE)

    def test_the_words_are_port_pys_own(self):
        src = open(os.path.join(HERE, "port.py"), encoding="utf-8").read()
        for s in ['"STOPPED: %s', '"FAILED: "', '"a usage limit was hit"', '"the budget of $']:
            self.assertIn(s, src)
        self.assertTrue(wd.STOPPED.strip() in src and wd.FAILED.strip() in src)


if __name__ == "__main__":
    unittest.main()
