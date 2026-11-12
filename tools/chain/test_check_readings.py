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
        self.crate()
        self.reading(0x500000, 2)  # the ported fn's own function is read
        self.base = self.commit()

    def crate(self):
        """The repo as a Cargo workspace of one crate, which rust-analyzer needs to resolve a call."""
        write(os.path.join(self.repo, "Cargo.toml"), '[workspace]\nmembers = ["crates/x"]\nresolver = "2"\n')
        write(os.path.join(self.repo, "crates", "x", "Cargo.toml"), '[package]\nname = "x"\nversion = "0.0.0"\nedition = "2021"\n')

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

    def test_the_failure_shows_both_exits_as_commands_for_the_failed_addresses(self):
        write(self.lib, PORTED + "/// At 0x00600010.\npub const OTHER: u16 = 82;\n")
        rc, _, out = self.run_check()
        self.assertEqual(rc, 1)
        self.assertIn("chain.py read 0x00600000", out)
        self.assertIn('chain.py release <tag> --fn 0x00600000 --reason "<why>"', out)

    def test_a_stub_is_citable_without_readings(self):
        # Stub::ReturnFalse is a constant and RET: chain.py never reads it, so it counts as read; another unread fails.
        write(self.csv, "kind,gog-1.05,name\nfunction,0x00500000,AddItem\nfunction,0x00600000,Other\n"
                        "function,0x005C5E80,Stub::ReturnFalse\nfunction,0x00700000,End\n")
        write(self.lib, PORTED + "/// Slot 0x9C reaches Stub::ReturnFalse (0x005C5E80).\npub const NONE: bool = false;\n")
        rc, lines, _ = self.run_check()
        self.assertEqual((rc, lines), (0, []))
        write(self.lib, PORTED + "/// At 0x00600010.\npub const OTHER: bool = false;\n")
        rc, lines, _ = self.run_check()
        self.assertEqual(rc, 1)
        self.assertEqual(lines, ["0x00600000"])

    def daolib(self, note):
        """A DAOLib clone whose one commit has dev/NOTE.md, pinned by the repo's native/daolib.rev."""
        d = os.path.join(self.tmp.name, "daolib")
        write(os.path.join(d, "dev", "NOTE.md"), note)
        run = lambda *a: subprocess.run(["git", "-C", d, "-c", "user.name=t", "-c", "user.email=t@t", *a],
                                        capture_output=True, text=True, check=True).stdout.strip()
        run("init", "-q")
        run("add", "-A")
        run("commit", "-q", "-m", "note")
        write(os.path.join(self.repo, "native", "daolib.rev"), run("rev-parse", "HEAD") + "\n")
        os.environ["DAOLIB_REPO"] = d
        self.addCleanup(os.environ.pop, "DAOLIB_REPO", None)

    def test_a_reader_daolib_reads_is_citable_without_a_reading_of_its_own(self):
        # LocString::EnsureResolved is a reader chain.py stops as daolib-prefix (rules.daolib_owned): it counts as read
        # where DAOLib names it at the pinned commit. A daolib-prefixed reader DAOLib doesn't name is refused, and so is
        # a library-plumbing name chain.py also stops unread.
        write(self.csv, "kind,gog-1.05,name\nfunction,0x00500000,AddItem\nfunction,0x004D1E90,LocString::EnsureResolved\n"
                        "function,0x004D2000,LocString::GetText\nfunction,0x004D3000,Other\n"
                        "function,0x00600000,MemoryAllocator::Alloc\nfunction,0x00700000,End\n")
        self.daolib("LocString::EnsureResolved (0x004D1E90) resolves the string from the talk table.\n")
        write(self.lib, PORTED + "/// Resolved by LocString::EnsureResolved (0x004D1E90).\npub const TEXT: bool = false;\n")
        rc, lines, _ = self.run_check()
        self.assertEqual((rc, lines), (0, []))
        write(self.lib, PORTED + "/// LocString::GetText (0x004D2010).\npub const GOT: bool = false;\n")
        rc, lines, out = self.run_check()
        self.assertEqual((rc, lines), (1, ["0x004D2000"]))
        self.assertIn("NO DAOLIB READING 0x004D2000 LocString::GetText", out)
        write(self.lib, PORTED + "/// MemoryAllocator::Alloc (0x00600010).\npub const ALLOC: bool = false;\n")
        rc, lines, _ = self.run_check()
        self.assertEqual((rc, lines), (1, ["0x00600000"]))

    def test_the_daolib_prefixes_are_whole_class_names(self):
        import rules
        self.assertTrue(rules.daolib_owned("Resource::GetBuffer"))
        self.assertFalse(rules.daolib_owned("ResourcePriority::Order"))
        self.assertFalse(rules.daolib_owned("ECString::Assign"))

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


class CallSites(unittest.TestCase):
    """What rust-analyzer resolves as a call of a ported fn: same-named fns, methods, re-exports."""
    setUp = CheckReadings.setUp
    git, commit, reading, run_check, crate = (CheckReadings.git, CheckReadings.commit, CheckReadings.reading,
                                              CheckReadings.run_check, CheckReadings.crate)

    def src(self, name, text):
        write(os.path.join(self.repo, "crates", "x", "src", name), text)

    def sites(self, lines):
        return sorted(x.split(" (")[0] for x in lines if x.startswith("CALLSITE"))

    def test_a_name_two_fns_share_is_resolved(self):
        self.src("a.rs", "/// Ports Run (0x00500010).\npub fn run() {}\n")
        self.src("b.rs", "pub fn run() {}\n")
        self.src("lib.rs", "pub mod a;\npub mod b;\n")
        self.base = self.commit()
        self.src("lib.rs", "pub mod a;\npub mod b;\nfn user() {\n    a::run();\n    b::run();\n}\n")
        code, lines, out = self.run_check()
        self.assertEqual(code, 1, out)
        self.assertEqual(self.sites(lines), ["CALLSITE crates/x/src/lib.rs:4 run"], lines)
        self.assertIn("no exe call site cited", lines[0])

    def test_a_method_call_is_found(self):
        self.src("lib.rs", "pub struct S;\nimpl S {\n    /// Ports Add (0x00500010).\n    pub fn add(&self) {}\n}\n")
        self.base = self.commit()
        self.src("lib.rs", "pub struct S;\nimpl S {\n    /// Ports Add (0x00500010).\n    pub fn add(&self) {}\n}\n"
                 "fn user(s: &S) {\n    s.add();\n}\n")
        code, lines, out = self.run_check()
        self.assertEqual(code, 1, out)
        self.assertEqual(self.sites(lines), ["CALLSITE crates/x/src/lib.rs:7 add"], lines)

    def test_a_call_through_a_re_export_is_found(self):
        self.src("inner.rs", "/// Ports Run (0x00500010).\npub fn run() {}\n")
        self.src("lib.rs", "mod inner;\npub use inner::run;\n")
        self.base = self.commit()
        self.src("lib.rs", "mod inner;\npub use inner::run;\nfn user() {\n    crate::run();\n}\n")
        code, lines, out = self.run_check()
        self.assertEqual(code, 1, out)
        self.assertEqual(self.sites(lines), ["CALLSITE crates/x/src/lib.rs:4 run"], lines)

    def test_a_use_line_is_no_call(self):
        self.src("inner.rs", "/// Ports Run (0x00500010).\npub fn run() {}\n")
        self.src("lib.rs", "mod inner;\n")
        self.base = self.commit()
        self.src("lib.rs", "mod inner;\npub use inner::run;\n")
        self.assertEqual(self.run_check()[:2], (0, []))

    def test_rust_analyzer_failing_exits_2(self):
        os.remove(os.path.join(self.repo, "Cargo.toml"))  # not a Cargo workspace: rust-analyzer knows no file
        os.remove(os.path.join(self.repo, "crates", "x", "Cargo.toml"))
        self.base = self.commit()
        write(self.lib, PORTED + "fn user() {\n    add_item();\n}\n")
        code, lines, out = self.run_check()
        self.assertEqual(code, 2, out)
        self.assertIn("rust-analyzer", out)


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



class IsCall(unittest.TestCase):
    """A reference is a call only when the fn is called; a system registered by value calls nothing."""

    def test_a_fn_as_a_value_is_no_call(self):
        from check_readings import is_call
        self.assertTrue(is_call("    let x = sync_area(w);", 12, "sync_area"))
        self.assertTrue(is_call("    state_of::<u8>(w);", 4, "state_of"))
        self.assertFalse(is_call("    script_effects.after(sync_area),", 25, "sync_area"))
        self.assertTrue(is_call("    let a = \U0001F600 + f(w);", 17, "f"))  # a UTF-16 surrogate pair before it


if __name__ == "__main__":
    unittest.main()
