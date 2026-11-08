"""Tests of extras.py's pure parts (no Ghidra, no agent): python -m unittest discover tools/chain"""
import os
import sys
import tempfile
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import extras  # noqa: E402


class Scc(unittest.TestCase):
    def test_callees_first_and_cycle_by_address(self):
        # a -> b -> c -> b (a cycle b,c), a -> d; d is a leaf
        edges = {"a": ["b", "d"], "b": ["c"], "c": ["b"], "d": []}
        order, deps = extras.scc_order(set(edges), edges)
        pos = {n: i for i, n in enumerate(order)}
        self.assertLess(pos["d"], pos["a"])
        self.assertLess(max(pos["b"], pos["c"]), pos["a"])
        self.assertLess(pos["b"], pos["c"])  # inside the component: by address
        self.assertEqual(deps["c"], ["b"])
        self.assertEqual(deps["b"], [])  # the edge b -> c back to the later member is dropped: no wait on a cycle
        self.assertEqual(sorted(deps["a"]), ["b", "d"])
        self.assertEqual(extras.scc_order(set(edges), edges), (order, deps))  # deterministic

    def test_self_loop_and_chain(self):
        edges = {"x": ["x", "y"], "y": ["z"], "z": []}
        order, deps = extras.scc_order(set(edges), {k: [e for e in v if e != k] for k, v in edges.items()})
        self.assertEqual(order, ["z", "y", "x"])


class Uncited(unittest.TestCase):
    SRC = '''//! module doc
/// Does it (0x00ABCDEF).
pub fn cited() {
    let x = 1;
}

fn body_cites() {
    // 0x00123456
}

pub(crate) fn uncited(a: u32) -> u32 {
    if a > 0 { a } else { 0 }
}

#[test]
fn a_test() {}

trait T { fn decl(&self); }
'''

    def test_fns(self):
        got = {n: bool(extras.EXE_ADDR.search(b)) for n, _, b in extras.rust_fns(self.SRC)}
        self.assertEqual(got, {"cited": True, "body_cites": True, "uncited": False})


class Prior(unittest.TestCase):
    FACTS = {"callees": [{"address": "0x00000100"}], "ranges": [["0x00001000", "0x00001100"]]}

    def test_evidence_must_be_accounted_for(self):
        p = {"evidence": "ret at 0x00001010; calls 0x00000100; global 0x00C0FFEE"}
        ans = {"prior": {"verdict": "agree", "where": "the global is read at the end"}, "fields": []}
        errs = extras.prior_errors("0x00001000", self.FACTS, ans, p)
        self.assertEqual(len(errs), 1)
        self.assertIn("0x00C0FFEE", errs[0])
        ans["fields"] = [{"object": "global", "offset": "0x00C0FFEE", "name": "g", "access": "read"}]
        self.assertEqual(extras.prior_errors("0x00001000", self.FACTS, ans, p), [])

    def test_none_must_match(self):
        self.assertTrue(extras.prior_errors("0x1", self.FACTS, {"prior": {"verdict": "agree", "where": "somewhere"}}, None))
        self.assertTrue(extras.prior_errors("0x1", self.FACTS, {"prior": {"verdict": "none", "where": ""}}, {"evidence": ""}))
        self.assertEqual(extras.prior_errors("0x1", self.FACTS, {"prior": {"verdict": "none", "where": ""}}, None), [])


class Locks(unittest.TestCase):
    def test_hold_and_stale(self):
        d = tempfile.mkdtemp()
        self.assertTrue(extras.acquire(d, "0x1", "a"))
        self.assertFalse(extras.acquire(d, "0x1", "b", wait=False))
        os.utime(os.path.join(d, "locks", "0x1.lock"), (time.time() - 4000,) * 2)
        self.assertTrue(extras.acquire(d, "0x1", "c", wait=False))  # stale after an hour
        extras.release(d, "0x1")
        self.assertTrue(extras.acquire(d, "0x1", "d", wait=False))


class Cited(unittest.TestCase):
    def test_by_address_not_name(self):
        hits = ["crates/x.rs:3: // 0x0062EA50 IsZero", "crates/x.rs:9: fn is_zero_xyz()"]
        self.assertTrue(extras.cited_by_address(hits, "0x0062EA50"))
        self.assertFalse(extras.cited_by_address(hits[1:], "0x0062EA50"))


class BudgetCap(unittest.TestCase):
    """The cap counts every dollar and no function starts that could take the total past it (a fake cost source)."""

    def run_fake(self, costs, cap, workers=3, base=0.0):
        """The scheduler's own calls: try_start before a start, add as calls are paid, end when a function finishes."""
        b = extras.Budget(cap=cap, base=base)
        queue, running, done = list(costs), {}, []
        while queue or running:
            while queue and len(running) < workers and b.try_start("n%d" % (len(done) + len(running))):
                k = "n%d" % (len(done) + len(running))
                running[k] = queue.pop(0)
            if not running:
                break
            k = next(iter(running))
            c = running.pop(k)
            b.add(k, c / 2)  # a call paid while the function is in flight
            b.add(k, c / 2)
            b.end(k)
            done.append(c)
            b.per_function, b.measured = extras.mean(done, extras.DEFAULT_PER_FUNCTION), True
        return b, done

    def test_in_flight_work_does_not_pass_the_cap(self):
        # f2r: $12 cap, functions of about $4.3, three workers: the old check saw only finished nodes and ended at $13+
        b, done = self.run_fake([4.3] * 10, 12.0)
        self.assertLessEqual(b.spent, 12.0)
        self.assertEqual(b.spent, sum(done))
        self.assertGreaterEqual(len(done), 2)

    def test_started_functions_are_projected_not_just_spent(self):
        b = extras.Budget(cap=12.0)
        b.per_function, b.measured = 4.0, True
        self.assertTrue(b.try_start("a"))
        self.assertTrue(b.try_start("b"))
        self.assertTrue(b.try_start("c"))   # 12.0 expected: exactly the cap
        self.assertFalse(b.try_start("d"))
        b.add("a", 1.0)
        self.assertEqual(b.spent, 1.0)
        self.assertEqual(b.expected(), 3.0 + 4.0 + 4.0)
        b.end("a")
        self.assertEqual(b.projected(), 1.0 + 8.0)

    def test_one_at_a_time_until_a_cost_is_measured(self):
        b = extras.Budget(cap=100.0)
        self.assertTrue(b.try_start("a"))
        self.assertFalse(b.try_start("b"))
        b.measure({"a": {"cost_total": 4.3}})
        self.assertTrue(b.try_start("b"))

    def test_failed_calls_count(self):
        b = extras.Budget(cap=10.0, base=2.0)
        b.add(None, extras.cost_from_output('{"total_cost_usd": 1.5, "is_error": true}'))
        self.assertEqual(b.spent, 3.5)
        self.assertEqual(extras.cost_from_output("not json"), 0.0)

    def test_over_the_cap_nothing_starts_and_no_cap_always_starts(self):
        b = extras.Budget(cap=5.0, base=5.0)
        self.assertTrue(b.would_pass())
        self.assertFalse(b.try_start("x"))
        self.assertTrue(extras.Budget().try_start("x"))
        self.assertFalse(extras.Budget().would_pass())

    def test_force_and_measure(self):
        b = extras.Budget(cap=3.0)
        self.assertFalse(b.try_start("a", 1.0))
        self.assertTrue(b.try_start("a", 1.0, force=True))
        self.assertEqual(b.measure({"x": {"cost_total": 4.0}, "y": {"cost_total": 2.0}, "z": {}}), 3.0)


if __name__ == "__main__":
    unittest.main()
