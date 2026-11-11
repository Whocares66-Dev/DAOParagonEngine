"""Tests of the two gates against unsettled readings (no Ghidra, no network): python -m unittest discover tools/chain
check_readings.py over a tiny git repo and a temp reading cache, and chain.py's spec/porter refusing an unreconciled node."""
import argparse
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import chain  # noqa: E402

CHECK = os.path.join(HERE, "check_readings.py")
LIB = "pub fn add_item() {}\n"
# The doc cites an instruction inside the exe function at 0x00500000, which the fn ports.
PORTED = "/// Ports AddItem (0x00500010).\n" + LIB


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


class CheckReadings(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = os.path.join(self.tmp.name, "repo")
        self.cache = os.path.join(self.tmp.name, "cache")
        self.csv = os.path.join(self.tmp.name, "addresses.csv")
        os.makedirs(self.repo)
        os.makedirs(os.path.join(self.cache, "exe"))
        write(self.csv, "kind,gog-1.05\nfunction,0x00500000\nfunction,0x00600000\nfunction,0x00700000\n")
        self.git("init", "-q")
        self.lib = os.path.join(self.repo, "crates", "x", "src", "lib.rs")
        write(self.lib, PORTED)
        self.reading(0x500000, 2)  # the ported fn's own function is read
        self.base = self.commit()

    def git(self, *args):
        r = subprocess.run(["git", "-C", self.repo, "-c", "user.name=t", "-c", "user.email=t@t", *args],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.strip()

    def commit(self):
        self.git("add", "-A")
        return self.git("write-tree")  # a tree, as the gate passes

    def reading(self, addr, n, double_read=None):
        r = {"readings": n}
        if double_read:
            r["double_read"] = double_read
        write(os.path.join(self.cache, "exe", "0x%08X.json" % addr), json.dumps(r))

    def run_check(self):
        head = self.commit()
        out = os.path.join(self.tmp.name, "list.txt")
        env = dict(os.environ, CHAIN_CACHE=self.cache, ADDRLIB_CSV=self.csv)
        r = subprocess.run([sys.executable, CHECK, self.repo, self.base, head, "--list", out], capture_output=True, text=True, env=env)
        lines = []
        if os.path.exists(out):
            with open(out, encoding="utf-8") as f:
                lines = f.read().splitlines()
        return r.returncode, lines, r.stdout

    def test_a_data_table_is_citable_without_readings(self):
        # InitializeCommands (0x00675210) holds the script commands' ids and no behaviour; another unread function fails.
        write(self.csv, "kind,gog-1.05\nfunction,0x00500000\nfunction,0x00600000\nfunction,0x00675210\nfunction,0x00700000\n")
        write(self.lib, PORTED + "/// PrintToLogWindow's id, registered at 0x00675357.\npub const PRINT: u16 = 82;\n")
        rc, lines, _ = self.run_check()
        self.assertEqual((rc, lines), (0, []))
        write(self.lib, PORTED + "/// At 0x00600010.\npub const OTHER: u16 = 82;\n")
        rc, lines, _ = self.run_check()
        self.assertEqual(rc, 1)
        self.assertEqual(lines, ["0x00600000"])

    def test_new_call_without_an_exe_call_site_fails(self):
        write(self.lib, PORTED + "fn user() {\n    add_item();\n}\n")
        code, lines, _ = self.run_check()
        self.assertEqual(code, 1)
        self.assertEqual(len(lines), 1)
        self.assertTrue(lines[0].startswith("CALLSITE crates/x/src/lib.rs:4 add_item (0x00500000): no exe call site cited"), lines)

    def test_an_attribute_is_no_call(self):
        # A ported fn named like a derive macro: #[derive(...)] above an enum is not a call to it.
        write(self.lib, "/// Ports Derive (0x00500010).\npub fn derive() {}\n#[derive(Clone, Copy)]\npub enum E { A }\n")
        code, lines, _ = self.run_check()
        self.assertEqual((code, lines), (0, []))

    def test_call_site_cited_in_a_read_function_passes(self):
        self.reading(0x600000, 2)
        write(self.lib, PORTED + "/// Its call at 0x00600020.\nfn user() {\n    add_item();\n}\n")
        code, lines, out = self.run_check()
        self.assertEqual((code, lines), (0, []), out)

    def test_call_site_cited_on_the_line_passes(self):
        self.reading(0x600000, 1)  # the driver's own single-reading class
        write(self.lib, PORTED + "fn user() {\n    add_item(); // 0x00600020\n}\n")
        self.assertEqual(self.run_check()[0], 0)

    def test_an_inlined_call_site_on_the_line_passes(self):
        # The exe inlines AddItem into a caller: the call line cites an instruction inside the port's own exe function.
        write(self.lib, PORTED + "fn user() {\n    add_item(); // inlined at 0x00500040\n}\n")
        self.assertEqual(self.run_check()[0], 0)

    def test_call_site_in_an_unreconciled_function_fails(self):
        for reading in (None, 1):  # no reading; a function read once for a spec only
            with self.subTest(reading=reading):
                for f in os.listdir(os.path.join(self.cache, "exe")):
                    if f != "0x00500000.json":
                        os.remove(os.path.join(self.cache, "exe", f))
                if reading:
                    self.reading(0x600000, 1, ["read for the future port's spec"])
                write(self.lib, PORTED + "/// Its call at 0x00600020.\nfn user() {\n    add_item();\n}\n")
                code, lines, _ = self.run_check()
                self.assertEqual(code, 1)
                site = [x for x in lines if x.startswith("CALLSITE")]
                self.assertEqual(len(site), 1, lines)
                self.assertIn("call site 0x00600020 in 0x00600000 has no reconciled reading", site[0])

    def test_test_code_is_exempt(self):
        write(self.lib, PORTED + "#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn t() {\n        add_item();\n    }\n}\n")
        write(os.path.join(self.repo, "crates", "x", "tests", "contract.rs"), "#[test]\nfn c() {\n    x::add_item();\n}\n")
        code, lines, out = self.run_check()
        self.assertEqual((code, lines), (0, []), out)

    def test_a_ported_fns_own_exe_function_is_exempt(self):
        write(self.lib, PORTED + "/// A helper of AddItem (0x00500020).\nfn helper() {\n    add_item();\n}\n")
        self.assertEqual(self.run_check()[0], 0)

    def test_new_address_in_an_unread_function_still_fails(self):
        write(self.lib, PORTED + "/// Ports Other (0x00700010).\nfn other() {}\n")
        code, lines, _ = self.run_check()
        self.assertEqual(code, 1)
        self.assertEqual(lines, ["0x00700000"])


class Unsettled(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.run_dir = os.path.join(self.tmp.name, "run")
        os.makedirs(os.path.join(self.run_dir, "spec"))
        old = chain.CACHE
        chain.CACHE = os.path.join(self.tmp.name, "cache")
        self.addCleanup(setattr, chain, "CACHE", old)
        os.makedirs(os.path.join(chain.CACHE, "exe"))
        self.nodes = {"0x00500000": {"status": "failed", "name": "F"},
                      "0x00600000": {"status": "done", "name": "G"},  # done, but only a spec-only reading is stored
                      "0x00700000": {"status": "queued", "name": "Q"}}
        with open(os.path.join(chain.CACHE, "exe", "0x00600000.json"), "w") as f:
            json.dump({"readings": 1, "double_read": ["read for the future port's spec"]}, f)
        with open(os.path.join(self.run_dir, "state.json"), "w") as f:
            json.dump({"nodes": self.nodes, "snapshot": self.tmp.name, "roots": [], "commit": "c" * 40}, f)
        self.stale = [os.path.join(self.run_dir, "spec", k + ".md") for k in self.nodes]
        for p in self.stale:
            write(p, "an earlier run's spec\n")

    def test_spec_writes_nothing_for_an_unreconciled_node_and_removes_a_stale_one(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            chain.cmd_spec(argparse.Namespace(run=self.run_dir, root_order=False))
        self.assertEqual([os.path.exists(p) for p in self.stale], [False, False, False])
        self.assertIn("0x00500000 F: not reconciled (failed): no spec", out.getvalue())
        self.assertIn("0x00600000 G: not reconciled (done): no spec", out.getvalue())

    def test_porter_refuses_the_same_nodes(self):
        hb = os.path.join(self.tmp.name, "hb.json")
        with open(hb, "w") as f:
            json.dump({"functions": [{"address": "0x00500000", "verdict": "equivalent", "branches": [], "fields": []}]}, f)
        out = io.StringIO()
        with contextlib.redirect_stdout(out), self.assertRaises(SystemExit) as e:
            chain.cmd_porter(argparse.Namespace(run=self.run_dir, handback=hb, patch=None))
        self.assertNotEqual(e.exception.code, 0)
        self.assertIn("0x00500000 F: not reconciled (failed): no spec", out.getvalue())


if __name__ == "__main__":
    unittest.main()
