"""Tests of `chain.py release <tag> --fn <addr> --reason <why>`, `open`'s needs-reading list and `take` skipping those until
a reading is stored (no Ghidra, no git, no network): python -m unittest discover tools/chain"""
import argparse
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import pipeline  # noqa: E402

FN, OTHER = "0x00500000", "0x00600000"
CALLEE = "0x00800000"  # what FN rests on; its read was tried and failed in setUp
WHY = "rests on %s, whose reading failed" % CALLEE


class Release(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.cache = os.path.join(self.tmp.name, "cache")
        os.makedirs(os.path.join(self.cache, "exe"))
        self.queue = os.path.join(self.tmp.name, "queue.json")
        self.run = os.path.join(self.tmp.name, "run-1")
        os.makedirs(self.run)
        os.makedirs(os.path.join(self.cache, "facts"))
        for p in (mock.patch.object(pipeline, "QUEUE", self.queue),
                  mock.patch.dict(os.environ, {"CHAIN_CACHE": self.cache}),
                  mock.patch.object(pipeline, "CACHE", self.cache),
                  mock.patch.object(pipeline, "FACTS", os.path.join(self.cache, "facts")),
                  mock.patch.object(pipeline, "READ_FAILED", os.path.join(self.cache, "read_failed.json")),
                  mock.patch.object(pipeline, "unmerged", lambda tag: 0)):
            p.start()
            self.addCleanup(p.stop)
        pipeline.queue_save({FN: {"tag": "a", "run": "run-1", "at": 1}, OTHER: {"tag": "a", "run": "run-1", "at": 1}})
        self.stored(CALLEE)
        with open(pipeline.READ_FAILED, "w", encoding="utf-8") as f:
            json.dump({CALLEE: 1}, f)

    def stored(self, addr):
        """A decompile in facts\\ for addr, as every function of the exe has."""
        with open(os.path.join(self.cache, "facts", addr + ".json"), "w", encoding="utf-8") as f:
            json.dump({"value": {}}, f)

    def release(self, tag="a", fn=FN, reason=WHY, force=False):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            pipeline.cmd_release(argparse.Namespace(tag=tag, force=force, fn=fn, reason=reason))
        return out.getvalue()

    def test_release_fn_hands_back_one_function_with_its_reason(self):
        self.release()
        q = pipeline.queue_load()
        self.assertEqual(q[OTHER]["tag"], "a")  # the rest of the takings stay
        self.assertIsNone(q[FN]["tag"])
        self.assertEqual(q[FN]["needs_reading"], WHY)
        self.assertEqual(list(pipeline.needs_reading("run-1")), [FN])
        self.assertEqual(pipeline.needs_reading("run-2"), {})

    def test_release_fn_needs_a_reason_and_the_tags_own_taking(self):
        with self.assertRaises(SystemExit):
            self.release(reason="")
        with self.assertRaises(SystemExit):
            self.release(tag="b")
        with self.assertRaises(SystemExit):
            self.release(fn="0x00700000")

    def test_release_fn_refuses_a_reason_that_names_no_function(self):
        with self.assertRaises(SystemExit) as e:
            self.release(reason="the callee is unread")
        self.assertIn("names no function", str(e.exception))
        self.assertEqual(pipeline.queue_load()[FN]["tag"], "a")

    def test_release_fn_refuses_a_callee_never_tried_and_names_the_read(self):
        untried = "0x00900000"
        self.stored(untried)
        with self.assertRaises(SystemExit) as e:
            self.release(reason="needs %s read" % untried)
        self.assertIn("chain.py read %s --tag a" % untried, str(e.exception))

    def test_release_fn_refuses_a_callee_already_read(self):
        read = "0x00a00000"
        self.stored(read)
        with open(os.path.join(self.cache, "exe", read + ".json"), "w", encoding="utf-8") as f:
            json.dump({"readings": 2}, f)
        with self.assertRaises(SystemExit) as e:
            self.release(reason="needs %s" % read)
        self.assertIn("already have a reconciled reading", str(e.exception))

    def test_release_fn_refuses_an_issue_number_as_a_reason(self):
        with self.assertRaises(SystemExit):
            self.release(reason="a live detail change, #386")
        self.assertEqual(pipeline.queue_load()[FN]["tag"], "a")

    def test_take_keeps_a_function_handed_to_an_issue(self):
        # An entry handed to an issue before release stopped taking issue numbers stays held for the keeper.
        q = pipeline.queue_load()
        q[FN] = {"tag": None, "run": "run-1", "at": 1, "needs_reading": "a live detail change, #386", "from": "a"}
        pipeline.queue_save(q)
        with open(os.path.join(self.cache, "exe", FN + ".json"), "w", encoding="utf-8") as f:
            json.dump({"readings": 2}, f)
        self.assertNotIn(FN, self.take())
        self.assertIsNone(pipeline.queue_load()[FN]["tag"])

    def test_release_fn_takes_a_callee_with_no_stored_decompile(self):
        self.release(reason="rests on 0x00b00000, which facts has not")
        self.assertIsNone(pipeline.queue_load()[FN]["tag"])

    def test_plain_release_still_gives_back_all_of_the_tags_takings(self):
        out = self.release(fn=None, reason=None)
        self.assertIn("released 2 functions", out)
        self.assertEqual(pipeline.queue_load(), {})

    def test_open_lists_needs_reading_apart(self):
        self.release()
        with mock.patch.object(pipeline, "states", lambda run: ({"nodes": {}}, {})):
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                pipeline.cmd_open(argparse.Namespace(run=self.run))
        self.assertIn("needs reading", out.getvalue())
        self.assertIn("%s: %s" % (FN, WHY), out.getvalue())

    def take(self, count=5):
        a = argparse.Namespace(run=self.run, count=count, tag="b", subsystem=None)
        st = {FN + "#1": ("open", ""), "0x00700000#1": ("open", "")}
        nodes = {FN: {}, "0x00700000": {}}
        with mock.patch.object(pipeline, "states", lambda run: ({}, st)), \
                mock.patch.object(pipeline, "load_state", lambda run: {"nodes": nodes}), \
                mock.patch.object(pipeline.portfiles, "citation_index", lambda repo: {}), \
                mock.patch.object(pipeline.portfiles, "locate", lambda *a: None), \
                mock.patch.object(pipeline.portfiles, "from_reading", lambda a: None), \
                mock.patch.object(pipeline, "write_port_files", lambda *a: None), \
                mock.patch.object(pipeline, "call_graph", lambda f: set()), \
                mock.patch.object(pipeline.subprocess, "run", lambda *a, **k: None), \
                contextlib.redirect_stdout(io.StringIO()):
            pipeline.cmd_take(a)
        with open(os.path.join(self.run, "take-b.txt"), encoding="utf-8") as f:
            return f.read()

    def test_take_skips_a_needs_reading_function_until_a_reading_is_stored(self):
        self.release()
        self.assertNotIn(FN, self.take())
        self.assertIn(FN, pipeline.queue_load())  # still waiting
        with open(os.path.join(self.cache, "exe", FN + ".json"), "w", encoding="utf-8") as f:
            json.dump({"readings": 2}, f)
        self.assertIn(FN, self.take())
        self.assertEqual(pipeline.queue_load()[FN]["tag"], "b")


class Claim(unittest.TestCase):
    """`chain.py claim <tag> <addr>...`: a porter's own functions taken in the queue, all or none."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.queue = os.path.join(self.tmp.name, "queue.json")
        self.run = os.path.join(self.tmp.name, "chain-1")
        os.makedirs(self.run)
        with open(os.path.join(self.run, "state.json"), "w", encoding="utf-8") as f:
            json.dump({"nodes": {FN: {}}}, f)
        diffs = {FN + "#1": ("open", ""), FN + "#2": ("ported", ""), OTHER + "#1": ("open", "")}
        for p in (mock.patch.object(pipeline, "QUEUE", self.queue),
                  mock.patch.object(pipeline.cr.extras, "run_dirs", lambda: [self.run]),
                  mock.patch.object(pipeline, "states", lambda run: (None, diffs))):
            p.start()
            self.addCleanup(p.stop)
        pipeline.queue_save({OTHER: {"tag": "b", "run": "run-1", "at": 1}})

    def claim(self, tag, *fns):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            pipeline.cmd_claim(argparse.Namespace(tag=tag, fn=list(fns)))
        return out.getvalue()

    def test_a_claimed_functions_open_differences_are_printed_as_the_claimers(self):
        out = self.claim("a", FN)
        self.assertIn("open in chain-1, now yours: %s#1" % FN, out)
        self.assertNotIn("#2", out)

    def test_free_functions_are_taken_for_the_tag(self):
        self.claim("a", "0x500000")
        self.assertEqual(pipeline.queue_load()[FN]["tag"], "a")

    def test_a_function_another_tag_holds_refuses_the_whole_claim(self):
        with self.assertRaises(SystemExit):
            self.claim("a", FN, OTHER)
        q = pipeline.queue_load()
        self.assertNotIn(FN, q)
        self.assertEqual(q[OTHER]["tag"], "b")

    def test_a_tags_own_or_a_needs_reading_function_can_be_claimed(self):
        pipeline.queue_save({FN: {"tag": None, "run": "run-1", "at": 1, "needs_reading": "why"},
                             OTHER: {"tag": "a", "run": "run-1", "at": 1}})
        self.claim("a", FN, OTHER)
        q = pipeline.queue_load()
        self.assertEqual((q[FN]["tag"], q[OTHER]["tag"]), ("a", "a"))
        self.assertNotIn("needs_reading", q[FN])


class CodeCitations(unittest.TestCase):
    """A difference is ported by a citation in code, never by one inside a test."""

    def test_only_code_lines_count(self):
        src = ["pub fn f() {}  // 0x00500000", "#[cfg(test)]", "mod tests {", "    // 0x00600000", "}",
               "pub fn g() {}  // 0x00700000"]
        added = [("crates/core/src/a.rs", n + 1, t) for n, t in enumerate(src)]
        added.append(("crates/core/tests/b.rs", 1, "// 0x00800000"))
        got = pipeline.code_citations(added, {"crates/core/src/a.rs": src})
        self.assertEqual(got, {0x00500000, 0x00700000})


if __name__ == "__main__":
    unittest.main()
