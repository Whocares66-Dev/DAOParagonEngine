"""Tests for watchdog.py: when the keeper's loop restarts the port run. Run: python -m unittest test_watchdog (in tools/chain)."""
import argparse
import io
import os
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest import mock

import port
import watchdog as wd

FAULT = ["batch b1: 5 functions, 5 commits, 12.0 min", "STOPPED: the build fails by itself, not by the batch's code, in x:"]
LIMIT = ["STOPPED: a usage limit was hit; run the same command again to go on"]
DONE = ["0x00401000 changed  agreed=True 3.0 agent-min $1.00", "batch b9: 5 functions, 5 commits, 14.0 min"]


class Decide(unittest.TestCase):
    def test_only_a_stopped_fault_with_no_restart_or_with_new_progress_restarts(self):
        cases = [
            (FAULT, False, 100, None, 50, 200, "restart"),
            (FAULT, False, 500, 300, 400, 600, "restart"),
            (FAULT, False, 500, 300, 200, 600, "wait"),
            (DONE, False, 100, 50, 90, 10_000, None),
            (FAULT, True, 100, None, 50, 10_000, None),
        ]
        for lines, running, log, marker, latest, now, expected in cases:
            with self.subTest(lines=lines, running=running, marker=marker, latest=latest):
                result = wd.decide(lines, running, log, marker, latest, now)
                self.assertEqual(result and result[0], expected)
                if expected == "wait":
                    self.assertEqual(result[1], "the last restart finished nothing: waiting for the keeper")

    def test_a_pair_with_no_write_for_forty_minutes_is_reported_not_restarted(self):
        now = 10_000
        pairs = [("pair-1", "b1-x", now - 60), ("pair-4", "b4-y", now - 40 * 60 - 1)]
        action, why = wd.decide(DONE, True, now, None, None, now, pairs)
        self.assertEqual(action, "wait")
        self.assertIn("pair-4 (b4-y", why)
        self.assertNotIn("pair-1", why)
        self.assertIsNone(wd.decide(DONE, True, now, None, None, now, pairs[:1]))
        self.assertIsNone(wd.decide(DONE, True, now, None, None, now, [("pair-4", "b4-y", now - 40 * 60)]))

    def test_a_usage_limit_waits_its_half_hour(self):
        self.assertIsNone(wd.decide(LIMIT, False, 1000, None, None, 1000 + 30 * 60))
        self.assertEqual(wd.decide(LIMIT, False, 1000, None, None, 1001 + 30 * 60)[0], "restart")

    def test_only_the_lines_after_the_last_restart_count(self):
        lines = FAULT + ["=== RESTART 19:40 ==="] + DONE
        self.assertIsNone(wd.decide(wd.after_mark(lines), False, 100, 50, 90, 10_000))
        self.assertEqual(wd.after_mark(DONE), DONE)

    def test_port_run_logs_delay_limits_but_restart_a_failed_batch_immediately(self):
        # Run the producer with a completed function costing $1 and one still pending.
        completed, pending = "0x00000001", "0x00000002"
        for reason in ("usage", "budget", "failure"):
            args = argparse.Namespace(addr=[completed, pending], pairs=1, batch=1, model="m", judge="j",
                                      budget=1 if reason == "budget" else None)
            stop = [port.cut_short({}, "You've hit your weekly limit")] if reason == "usage" else []
            with self.subTest(reason=reason), tempfile.TemporaryDirectory() as d, redirect_stdout(io.StringIO()) as out, \
                    mock.patch.multiple(port, STOP=stop, RECORDS=d, BASE=["base"], PAIRS_FILE=os.path.join(d, "pairs"),
                                        sh=mock.Mock(return_value=(0, "")), decided=set, home_file=lambda *_: "x.rs",
                                        record={completed: {"cost": 1}}.get, master_now=lambda: "base",
                                        run_batch=mock.Mock(side_effect=RuntimeError("failed batch"))):
                if reason == "failure":
                    # A traceback alone also causes a restart. Exercise the failure marker independently.
                    with mock.patch("traceback.format_exception", return_value=["batch aborted"]), self.assertRaises(SystemExit):
                        port.cmd_run(args)
                else:
                    port.cmd_run(args)
                lines = out.getvalue().splitlines()
                if reason == "failure":
                    self.assertEqual(wd.decide(lines, False, 100, None, None, 101)[0], "restart")
                else:
                    self.assertIsNone(wd.decide(lines, False, 100, None, None, 101))
                    self.assertEqual(wd.decide(lines, False, 100, None, None, 1901)[0], "restart")


if __name__ == "__main__":
    unittest.main()
