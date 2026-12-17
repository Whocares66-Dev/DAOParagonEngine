"""Tests of tools/coverage.py's ledger states: a function is ported only when the port pipeline compared it whole with
its decompile; a citation in the code alone makes it cited (#351, #497)."""
import importlib.util
import os
import tempfile
import unittest

# tools/coverage.py, loaded by its path: the name `coverage` is also the coverage.py package's.
_spec = importlib.util.spec_from_file_location(
    "paragon_coverage", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "coverage.py"))
coverage = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(coverage)


class LedgerState(unittest.TestCase):
    def test_ledger_state_from_the_available_evidence(self):
        # #497: CreateMainWindow 0x00416760 had a citation but its full-screen path was missing.
        cases = [
            # cited, compared, decision, read, state
            (True, False, None, True, "cited"),
            (True, True, None, True, "ported"),
            (False, True, None, True, "read"),
            (True, False, "replaced", False, "replaced"),
            (True, True, "not-needed", False, "ported"),
            (False, False, None, True, "read"),
            (False, False, None, False, "unread"),
        ]
        for cited, compared, decided, read, expected in cases:
            with self.subTest(cited=cited, compared=compared, decided=decided, read=read):
                self.assertEqual(coverage.state(cited, compared, decided, read), expected)


class Audits(unittest.TestCase):
    def test_only_kept_outcomes_count_as_compared(self):
        # port.py reverts a failed or cannot outcome out of its batch, so only same and changed leave a whole port.
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "port_audits.csv")
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write("gog,name,outcome,code_changed,agreed,batch,cost,minutes\n"
                        "0x00416760,CreateMainWindow,changed,True,,b,,\n"
                        "0x005DEE10,\"CClientOptions::ApplyVideoSelections, a comma\",same,False,True,b,,\n"
                        "0x00865B40,ResetDevice,failed,False,,b,,\n"
                        "0x00401000,Thing::Go,cannot,False,,b,,\n")
            self.assertEqual(coverage.audits(path), {"0x00416760", "0x005dee10"})

    def test_no_audits_file_compares_nothing(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(coverage.audits(os.path.join(d, "absent.csv")), set())


if __name__ == "__main__":
    unittest.main()
