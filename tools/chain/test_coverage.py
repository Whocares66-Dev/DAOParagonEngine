"""Tests of tools/coverage.py's ledger states: a function is ported only when the port pipeline compared it whole with
its decompile; a citation in the code alone makes it cited (#351, #497)."""
import importlib.util
import os
import sys
import tempfile
from pathlib import Path
import unittest

# tools/coverage.py, loaded by its path: the name `coverage` is also the coverage.py package's.
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
_spec = importlib.util.spec_from_file_location(
    "paragon_coverage", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "coverage.py"))
coverage = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(coverage)


class Citations(unittest.TestCase):
    def test_unique_implementation_beats_test_and_caller(self):
        with tempfile.TemporaryDirectory() as d:
            src = Path(d, "crates/example/src")
            src.mkdir(parents=True)
            (src / "a_tests.rs").write_text("// 0x0069B3D0 0x00416760 0x00400000")
            (src / "b.rs").write_text("fn test_0x00416760_works() {}\nconst MASK: u64 = 0x0040000012345678;")
            (src / "caller.rs").write_text("// 0x0069B3D0 0x00416760")
            (src / "play.rs").write_text("/// `CCObject::Play` (0x0069B3D0)\nfn play() {}")
            self.assertEqual(coverage.ported(d), {
                "0x0069b3d0": "crates/example/src/play.rs",
                "0x00416760": "crates/example/src/caller.rs",
                "0x00400000": "crates/example/src/a_tests.rs",
            })

    def test_refresh_preserves_prior_reviews_and_drops_dead_links(self):
        with tempfile.TemporaryDirectory() as d:
            dev = Path(d)
            ledger = dev / "exe_ledger.csv"
            summary = dev / "COVERAGE.md"
            summary.write_text("| Game | 2 | 1 | 2 | 1 | 1 | 2 | 1 | partial | where | why |\n")
            coverage.write_ledger(ledger, [
                ("Game", "0x00400000", "7", "Lost", "ported", "gone.rs", "yes", ""),
                ("Game", "0x00400001", "8", "Found", "cited", "moved.rs", "", ""),
            ])
            coverage.refresh_citations(dev, {"0x00400001": "live.rs"}, {"0x00400000"}, {}, set())
            self.assertIn("7,Lost,read,,yes,", ledger.read_text())
            self.assertIn("8,Found,cited,live.rs,,", ledger.read_text())
            self.assertEqual(summary.read_text(), "| Game | 2 | 1 | 2 | 1 | 1 | 1 | 0 | partial | where | why |\n")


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
