"""Tests of `chain.py settle` (no Ghidra, no agent): python -m unittest discover tools/chain"""
import argparse
import contextlib
import copy
import io
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import chain  # noqa: E402
import portfiles  # noqa: E402
import rules  # noqa: E402

ADDR, BR = "0x00001000", "0x0000010C"
DIS = "\n".join("%08x: %s" % (a, t) for a, t in [
    (0x100, "MOV EAX, dword ptr [ESI + 0x58]"), (0x103, "CMP word ptr [ESP + 0x14], AX"), (0x108, "NOP"),
    (0x10c, "JZ 0x00000200"), (0x110, "RET")])
FACTS = {"address": ADDR, "name": "F", "disassembly": DIS, "callees": [], "callers": [1], "branches": []}


def reading(op, operands):
    return {"address": ADDR, "name": "F", "summary": "s", "verdict": "equivalent", "paragon": [], "fields": [],
            "daolib_handoff": {"core": "", "lacks": ""}, "differences": [], "inferred": [], "callees": [],
            "branches": [{"address": BR, "operator": op, "operands": operands, "literals": [], "condition": "c", "effect": "e"}]}


def node():
    return {"status": "failed", "person_only": True, "name": "F", "error": ["x"],
            "readings": [reading("zero", ["+0x58"]), reading("==", ["+0x58", "arg:1"]), reading("==", ["+0x58", "arg:1"])]}


class SettleVerdict(unittest.TestCase):
    """`settle --verdict`: the keeper's verdict where the readings agree on the exe and differ only on Paragon's side."""

    def run_settle(self, readings, verdict):
        n = {"status": "failed", "name": "F", "error": ["x"], "readings": readings}
        state = {"nodes": {ADDR: n}, "commit": "c" * 40, "snapshot": "s"}
        a = argparse.Namespace(run="r", addr=ADDR, verdict=verdict, by="keeper", klass="", branch=None, reading=None,
                               evidence=None)
        with mock.patch.object(chain, "load", lambda run: state), \
                mock.patch.object(chain, "_cached", lambda kind, k: FACTS), \
                mock.patch.object(chain, "line_source", lambda snap: None), \
                mock.patch.object(chain, "put_exe", lambda *x: None), \
                mock.patch.object(chain, "put_cmp", lambda *x: None), \
                mock.patch.object(chain, "candidates", lambda *x: []), \
                mock.patch.object(chain, "save", lambda run, s: None), \
                contextlib.redirect_stdout(io.StringIO()):
            chain.cmd_settle(a)
        return n

    def test_takes_the_keepers_verdict_where_only_the_verdict_differs(self):
        rs = [dict(reading("==", ["+0x58", "arg:1"]), verdict=v) for v in ("not-needed", "different", "missing")]
        n = self.run_settle(rs, "different")
        self.assertEqual(n["status"], "done")
        self.assertEqual(n["answer"]["verdict"], "different")

    def test_refuses_where_the_readings_differ_on_the_exe(self):
        rs = [dict(reading("==", ["+0x58", "arg:1"]), verdict="different"),
              dict(reading("!=", ["+0x58", "arg:2"]), verdict="missing")]
        with self.assertRaises(SystemExit):
            self.run_settle(rs, "different")


class Settle(unittest.TestCase):
    def check(self, branch=BR, reading_="B", evidence=(BR, "0x00000103")):
        return chain.settle_check(node(), FACTS, branch, reading_, list(evidence))

    def test_takes_one_of_the_readings_and_stores_the_lines_from_the_facts(self):
        err, rec = self.check()
        self.assertIsNone(err)
        self.assertEqual(rec["reading"], "B")
        self.assertEqual(rec["lines"], ["00000103: CMP word ptr [ESP + 0x14], AX", "0000010C: JZ 0x00000200"])

    def test_refuses_new_text(self):
        self.assertIn("never new text", self.check(reading_="==")[0])
        self.assertIn("never new text", self.check(reading_="D")[0])

    def test_refuses_evidence_outside_the_function_or_without_the_branch(self):
        self.assertIn("outside the function", self.check(evidence=(BR, "0x00009999"))[0])
        self.assertIn("include the branch", self.check(evidence=("0x00000103",))[0])
        self.assertIn("not a jump", self.check(branch="0x00000103")[0])

    def test_refuses_a_node_that_is_not_failed_with_three_readings(self):
        n = node()
        n["status"] = "done"
        self.assertIsNotNone(chain.settle_check(n, FACTS, BR, "A", [BR])[0])

    def test_hand_choice_sets_the_branch_in_every_reading(self):
        rs = chain.apply_hand_settlements(node()["readings"], [{"branch": BR, "reading": "A"}])
        self.assertEqual({(r["branches"][0]["operator"], tuple(r["branches"][0]["operands"])) for r in rs}, {("zero", ("+0x58",))})

    def test_port_file_marks_the_branch_with_its_evidence(self):
        text = "\n".join(portfiles.hand_settled_text([{"branch": BR, "reading": "B", "by": "keeper", "class": "flag setter not adjacent",
                                                       "lines": ["0000010C: JZ 0x00000200"]}]))
        self.assertIn("HAND-SETTLED", text)
        self.assertIn("flag setter not adjacent", text)
        self.assertIn("0000010C: JZ", text)


class Command(unittest.TestCase):
    def run_settle(self, state, **kw):
        args = dict(run="r", addr=ADDR, branch=BR, reading="B", evidence="%s,0x00000103" % BR, by="keeper", klass="flag setter not adjacent")
        args.update(kw)
        saved = {}
        out = io.StringIO()
        with mock.patch.object(chain, "load", lambda run: state), mock.patch.object(chain, "save", lambda run, s: saved.update(s)), \
                mock.patch.object(chain, "_cached", lambda kind, k: FACTS), \
                mock.patch.object(chain, "compare_readings", lambda a, b, f, src=None: rules.compare(a, b, f, src)), \
                mock.patch.object(chain, "line_source", lambda snap: None), \
                mock.patch.object(chain, "put_exe") as pe, mock.patch.object(chain, "put_cmp") as pc, \
                mock.patch.object(chain, "candidates", lambda *a: []), contextlib.redirect_stdout(out):
            try:
                chain.cmd_settle(argparse.Namespace(**args))
                code = 0
            except SystemExit as e:
                code = e.code
        return code, out.getvalue(), saved, pe, pc

    def state(self):
        return {"commit": "abcdef0123456789", "snapshot": "s", "nodes": {ADDR: node()}}

    def test_settles_stores_reconciled_and_records_the_class(self):
        code, out, saved, pe, pc = self.run_settle(self.state())
        self.assertEqual(code, 0, out)
        n = saved["nodes"][ADDR]
        self.assertEqual(n["status"], "done")
        self.assertNotIn("person_only", n)
        self.assertEqual(n["hand_settled"][0]["class"], "flag setter not adjacent")
        self.assertEqual(n["hand_settled"][0]["by"], "keeper")
        pe.assert_called_once()
        pc.assert_called_once()

    def test_refusal_writes_nothing(self):
        code, out, saved, pe, pc = self.run_settle(self.state(), reading="==")
        self.assertEqual(code, 1)
        self.assertEqual(saved, {})
        pe.assert_not_called()

    def test_status_lists_the_settled_nodes_with_their_class(self):
        code, out, saved, pe, pc = self.run_settle(self.state())
        buf = io.StringIO()
        with mock.patch.object(chain, "load", lambda run: copy.deepcopy(saved or self.state())), contextlib.redirect_stdout(buf):
            chain.cmd_status(argparse.Namespace(run="r"))
        self.assertIn("settled by hand: %s" % ADDR, buf.getvalue())
        self.assertIn("flag setter not adjacent", buf.getvalue())


if __name__ == "__main__":
    unittest.main()
