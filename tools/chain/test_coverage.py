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
    def test_a_citation_alone_is_not_a_port(self):
        # #497: CreateMainWindow 0x00416760 was cited while its full-screen part was never carried over.
        self.assertEqual(coverage.state(cited=True, compared=False, decided=None, read=True), "cited")

    def test_a_cited_function_compared_whole_is_ported(self):
        self.assertEqual(coverage.state(cited=True, compared=True, decided=None, read=True), "ported")

    def test_a_comparison_the_code_no_longer_cites_is_not_a_port(self):
        self.assertEqual(coverage.state(cited=False, compared=True, decided=None, read=True), "read")

    def test_a_decision_stands_over_a_bare_citation(self):
        self.assertEqual(coverage.state(cited=True, compared=False, decided="replaced", read=False), "replaced")

    def test_a_comparison_stands_over_a_decision(self):
        self.assertEqual(coverage.state(cited=True, compared=True, decided="not-needed", read=False), "ported")

    def test_uncited_functions_are_read_or_unread(self):
        self.assertEqual(coverage.state(cited=False, compared=False, decided=None, read=True), "read")
        self.assertEqual(coverage.state(cited=False, compared=False, decided=None, read=False), "unread")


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
