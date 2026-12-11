"""Tests of port.py's and packet.py's own rules: where a Rust file's tests begin, which fn holds a citation, and which
answers are sent back."""
import argparse
import concurrent.futures
import json
import os
import tempfile
import threading
import time
import unittest
from unittest import mock

import packet
import port

RUST = """/// `Thing::Go` (0x00401000).
pub fn go(x: i32) -> i32 {
    if x > LIMIT {
        return 1;
    }
    0
}

const LIMIT: i32 = 4; // 0x00401010

#[cfg(test)]
mod tests {
    #[test]
    fn go_stops_at_the_limit() {}
}
"""


class Rules(unittest.TestCase):
    def test_code_of_takes_out_every_top_level_test_item_not_only_the_last(self):
        """A test added to an earlier of a file's test modules is no code change (29 of 36 tests-only audits read as
        code under split_tests, and would have gone to the judge)."""
        src = ("fn a() {}\n#[cfg(test)]\nmod t1 {\n    #[test]\n    fn x() {}\n}\nfn b() {}\n#[cfg(test)]\nuse foo::bar;\n"
               "#[cfg(test)]\n#[allow(x)]\nmod t2 {\n}\nfn c() {}\n")
        self.assertEqual(port.code_of(src), "fn a() {}\nfn b() {}\nfn c() {}\n")
        more = src.replace("    fn x() {}\n", "    fn x() {}\n    #[test]\n    fn y() {}\n")
        self.assertEqual(port.code_of(more), port.code_of(src))
        self.assertNotEqual(port.code_of(src.replace("fn b() {}", "fn b() { 1; }")), port.code_of(src))

    def test_a_file_of_tests_is_all_tests(self):
        for path in ("crates/core/src/items/tests.rs", "crates/data/tests/ldf_types.rs"):
            self.assertTrue(port.TEST_FILE.search(path), path)
        self.assertFalse(port.TEST_FILE.search("crates/core/src/world.rs"))

    def test_a_files_tests_are_its_last_top_level_test_item(self):
        code, tests = port.split_tests(RUST)
        self.assertTrue(code.endswith("// 0x00401010\n\n"))
        self.assertTrue(tests.startswith("#[cfg(test)]\nmod tests {"))
        self.assertEqual(port.split_tests("fn a() {}\n"), ("fn a() {}\n", ""))

    def test_a_citation_in_a_doc_or_a_body_gives_the_whole_fn_and_one_outside_gives_none(self):
        lines = RUST.splitlines()
        self.assertEqual(packet.enclosing_fn(lines, 0), (0, 6))   # in the doc: the fn below, doc included
        self.assertEqual(packet.enclosing_fn(lines, 3), (0, 6))   # in the body
        self.assertIsNone(packet.enclosing_fn(lines, 8))          # the const after the fn

    def test_a_citation_in_a_file_of_comments_only_is_in_no_fn(self):
        self.assertIsNone(packet.enclosing_fn(["//! Cites 0x007FB570.", "//! And 0x007CAB80."], 0))
        self.assertIsNone(packet.enclosing_fn(["fn a() {", "}", "// after 0x007FB570"], 2))

    def test_a_call_the_service_refused_stops_the_run_and_is_not_the_agents_cannot(self):
        refused = {"subtype": "success", "is_error": True, "api_error_status": 403, "terminal_reason": "api_error",
                   "result": "Failed to authenticate. API Error: 403 Attention Required! | Cloudflare"}  # as it was logged
        self.assertIn("API error 403", port.cut_short(refused, ""))
        self.assertEqual(port.cut_short({}, "You've hit your 5-hour limit"), "a usage limit was hit")
        self.assertIsNone(port.cut_short({"structured_output": {"verdict": "cannot"}}, ""))  # the agent's own word
        self.assertIsNone(port.cut_short({}, ""))  # no answer and no error: a killed or stalled call, as before

    def test_an_answer_that_says_it_did_not_read_is_caught(self):
        for said in ("I did not read the rest of the load path", "slot +0x1cc, which I did not resolve", "unverified",
                     "so I have not confirmed", "I did not check whether any shipped file has that"):
            self.assertTrue(port.NOT_READ.search(said), said)
        self.assertIsNone(port.NOT_READ.search("the exe reads the stack size and Paragon does the same"))

    def test_an_x87_line_whose_destination_ghidra_does_not_print_is_marked(self):
        shown = packet.strip("007e6ac3: FMUL ST1\n007e6acd: FMUL float ptr [ESI + 0x46c]\n0081143f: FSUB ST0,ST1\n007e6ad3: FADDP")
        self.assertEqual([("not shown" in l) for l in shown.splitlines()], [True, False, False, False])

    def test_an_indirect_call_has_its_slot_from_the_call_or_the_registers_load_and_an_import_has_none(self):
        f = {"name": "C::G", "indirect": [
            {"site": "0x1", "ins": "CALL dword ptr [EDX + 0x48]", "prev": []},
            {"site": "0x2", "ins": "JMP EAX", "prev": ["MOV EAX,dword ptr [EDX + 0x10]"]},
            {"site": "0x3", "ins": "CALL dword ptr [0x00ada4ec]", "prev": ["PUSH ESI"]},   # an import: this raised
            {"site": "0x4", "ins": "JMP EAX", "prev": ["CMP dword ptr [ECX + 0x70],0x0"]}]}
        with mock.patch.object(packet, "_SLOTS", {0x10: [("C", "0x00401000", "C::F")]}):
            lines = [line for line, _ in packet.virtual_targets(f)]
        self.assertEqual(["(slot +" in l for l in lines], [True, True, False, False])
        self.assertIn("if the object is a C, 0x00401000 C::F", lines[1])

    def test_a_callee_that_is_an_import_is_listed_as_one(self):
        f = {"address": "0x00401000", "name": "C::G", "decompile": "", "disassembly": "",
             "callees": [{"address": "USER32.DLL::GetCursorPos", "name": "USER32.DLL::GetCursorPos"}]}  # this raised
        with mock.patch.multiple(packet, facts=lambda a: f, rust=lambda a, repo: ([], [])):
            self.assertIn("- USER32.DLL::GetCursorPos: an import", packet.packet("0x00401000", "."))

    def test_the_batch_is_settled_once_after_the_judge_over_what_lands(self):
        """A's results where the two agreed, the judge's where they differed: one settle; B's work is never checked."""
        answer = {"left": []}
        ra = {x: {"commits": ["a" + x], "failed": None, "answer": answer} for x in ("0x1", "0x2")}
        rb = {x: {"commits": ["b" + x], "failed": None, "answer": answer} for x in ("0x1", "0x2")}
        judged = {"commits": ["j2"], "failed": None, "session": "s"}
        settled = []

        def agent_batch(addrs, name, model, st):
            st["slots"].setdefault(name, {"head": "h"})
            return ("wa", {}, ra) if name.startswith("a") else ("wb", {}, rb)

        def compare(addrs, k, judge, st, until):
            st["why"].update({"0x1": {"differs": False, "why": ""}, "0x2": {"differs": True, "why": "they differ"}})

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, RECORDS=d, agent_batch=agent_batch, compare=compare, settle=lambda wt, env, results, *rest: settled.append(dict(results)),
                stages=lambda *a, **k: dict(judged), write_record=lambda *a: "changed", sh=lambda *a, **k: (0, ""),
                head=lambda wt: "h", diff_of=lambda wt, r: ""), mock.patch.object(port.pk, "packet", lambda addr, wt: ""):
            port.run_batch(["0x1", "0x2"], 1, "m", "j", "base")
        self.assertEqual(len(settled), 1)
        self.assertIs(settled[0]["0x1"], ra["0x1"])
        self.assertEqual(settled[0]["0x2"]["commits"], ["j2"])

    def one_reading(self, x, changed):
        """compare over an audited function read once: what it decided, and whether the comparator was asked."""
        ended = threading.Event()
        ended.set()
        asked = []
        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, ask=lambda *a, **k: asked.append(1) or ({}, 0, 0, 0, None), code_changed=lambda wt, r: changed):
            st = {"path": os.path.join(d, "pair-1.json"), "one": ["0x1"], "slots": {"a1": {"results": {"0x1": x}}}, "why": {}}
            port.compare(["0x1"], 1, "j", st, ended)
        return st["why"]["0x1"], asked

    def test_an_audited_function_that_changes_only_tests_is_read_once_and_not_judged(self):
        x = {"commits": ["c1"], "failed": None, "answer": {"verdict": "changed", "summary": "tests"}}
        w, asked = self.one_reading(x, changed=False)
        self.assertFalse(w["differs"])
        self.assertEqual(w["keep"], "A")
        self.assertEqual(asked, [], "no comparison and no second reading")

    def test_an_audited_function_whose_code_changes_goes_to_the_judge(self):
        x = {"commits": ["c1"], "failed": None, "answer": {"verdict": "changed", "summary": "ported"}}
        w, asked = self.one_reading(x, changed=True)
        self.assertTrue(w["differs"])
        self.assertIn("changed code", w["why"])
        self.assertEqual(asked, [])

    def test_an_audited_function_takes_one_agent_and_an_unported_one_two(self):
        """B's slot reads only the batch's unported functions; a batch of audits takes no second slot."""
        given = {}

        def agent_batch(addrs, name, model, st):
            given[name[0]] = list(addrs)
            st["slots"].setdefault(name, {"head": "h"})
            return ("w" + name[0], {}, {})

        for audits, want_b in ((["0x1"], ["0x2"]), (["0x1", "0x2"], None)):
            given.clear()
            with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                    port, RECORDS=d, agent_batch=agent_batch, compare=lambda *a: None, audited=lambda addrs: audits,
                    settle=lambda *a: None, onto_master=lambda *a: None, sh=lambda *a, **k: (0, ""), head=lambda wt: "h"):
                port.run_batch(["0x1", "0x2"], 1, "m", "j", "base")
            self.assertEqual(given["a"], ["0x1", "0x2"])
            self.assertEqual(given.get("b"), want_b)

    def test_an_unported_function_still_gets_two_readings_and_the_judge_on_difference(self):
        answer = {"verdict": "changed", "summary": "ported", "contract": [], "left": []}
        x = {"commits": ["c1"], "failed": None, "answer": answer}
        y = {"commits": ["c2"], "failed": None, "answer": answer}
        ended = threading.Event()
        ended.set()
        asked = []

        def ask(*a, **k):
            asked.append(1)
            return {"equivalent": False, "keep": "neither", "differences": []}, 0.1, 1, 0.1, "s"

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(port, ask=ask, diff_of=lambda wt, r: "d"),                 mock.patch.object(port.pk, "packet", lambda addr, wt: ""):
            st = {"path": os.path.join(d, "pair-1.json"), "one": [], "slots": {"a1": {"results": {"0x1": x}}, "b1": {"results": {"0x1": y}}},
                  "why": {}}
            port.compare(["0x1"], 1, "j", st, ended)
        self.assertEqual(asked, [1])
        self.assertTrue(st["why"]["0x1"]["differs"])

    def test_no_agent_is_given_a_build_command(self):
        """Principle 5: the script type-checks once at the item's end; an agent builds nothing while it writes."""
        self.assertFalse([t for t in port.TOOLS if "build.ps1" in t or "cargo" in t])
        self.assertNotIn("build.ps1", port.BRIEF)

    def test_a_batch_whose_agent_raises_ends_and_says_so(self):
        """It once never ended: the comparison waited for the agents' end, which the exception skipped."""
        def raises(addrs, name, model, st):
            raise TypeError("the packet could not be made")

        ended = []

        def batch():
            try:
                port.run_batch(["0x00000011"], 1, "m", "j", "base")
            except TypeError as e:
                ended.append(str(e))

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(port, RECORDS=d, agent_batch=raises):
            t = threading.Thread(target=batch, daemon=True)
            t.start()
            t.join(30)
        self.assertEqual(ended, ["the packet could not be made"])

    def test_a_function_found_equivalent_and_then_failed_by_the_batchs_check_differs(self):
        answer = {"verdict": "changed", "summary": "ported"}
        x = {"commits": ["c1"], "failed": "the batch's tests fail", "answer": answer}  # marked by the check, after
        y = {"commits": ["c2"], "failed": None, "answer": answer}
        ended = threading.Event()
        ended.set()

        def no_agent(*a, **k):
            raise AssertionError("a failed function is not sent to the comparator")

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(port, ask=no_agent):
            st = {"path": os.path.join(d, "pair-1.json"), "slots": {"a1": {"results": {"0x1": x}}, "b1": {"results": {"0x1": y}}},
                  "why": {"0x1": {"commits": [["c1"], ["c2"]], "differs": False}}}  # compared as equivalent before the check
            port.compare(["0x1"], 1, "j", st, ended)
        self.assertTrue(st["why"]["0x1"]["differs"])
        self.assertEqual(st["why"]["0x1"]["failed"], [True, False])

    def test_a_failure_goes_to_the_function_whose_commit_wrote_the_line_it_names(self):
        with tempfile.TemporaryDirectory() as d:
            git = lambda *a: port.sh("git", "-c", "user.name=t", "-c", "user.email=t@t", *a, cwd=d)[1].strip()
            path = os.path.join(d, "crates", "core", "src", "world.rs")
            os.makedirs(os.path.dirname(path))

            def commit(text):
                with open(path, "a", newline="\n") as f:
                    f.write(text)
                git("add", "-A")
                git("commit", "-q", "-m", "c")
                return git("rev-parse", "HEAD")

            git("init", "-q")
            commit("fn there_before() {}\n")
            a = {"commits": [commit("fn a() {}\n")], "answer": {"contract": [{"test": "a_keeps_its_rule"}]}}
            b = {"commits": [commit("fn b() { let n = 24; }\n")], "answer": {"contract": [{"test": "b_keeps_its_rule"}]}}
            done = [a, b]
            lint = "the lint flags:\ncrates/core/src/world.rs:3\tNUMBER\tfn b() { let n = 24; }\n1 flagged"
            self.assertEqual(port.owners(d, done, lint), [b])  # the line is b's, though a's commit is in the file too
            clippy = "clippy fails:\nerror: needless\n  --> crates\\core\\src\\world.rs:2:1"
            self.assertEqual(port.owners(d, done, clippy), [a])
            # A line neither wrote: both changed the file. A file neither changed: all. A named test: its function, with
            # the function of any line the report names besides.
            self.assertEqual(port.owners(d, done, "panicked at crates/core/src/world.rs:1:1"), [a, b])
            self.assertEqual(port.owners(d, done, "panicked at crates/core/tests/items.rs:9:5"), [a, b])
            self.assertEqual(port.owners(d, done, "test tests::a_keeps_its_rule ... FAILED\npanicked at crates/core/src/world.rs:2:1"), [a])
            # One function's failing test and another's lint line in one report: both are told (b7-1115-181845).
            self.assertEqual(port.owners(d, done, "test tests::a_keeps_its_rule ... FAILED\n" + lint), [a, b])

    def test_a_failed_link_or_build_script_is_the_builds_own_fault_but_for_a_symbol_the_batch_declared(self):
        link = "error: linking with `rust-lld.exe` failed: exit code: 1"
        declared = lambda symbol: symbol == "dl_angle_to_sphere_edge_degrees"  # what the worktree's Rust names
        self.assertTrue(port.fails_by_itself(link, declared))
        self.assertTrue(port.fails_by_itself("error: failed to run custom build command for `paragon-assets v0.1.0`", declared))
        self.assertFalse(port.fails_by_itself("error[E0308]: mismatched types\n  --> crates/core/src/x.rs:3:5", declared))
        self.assertFalse(port.fails_by_itself(link + "\n  = note: rust-lld: error: undefined symbol: dl_angle_to_sphere_edge_degrees", declared))
        # A killed build's corrupt incremental cache: the machine's, alone or beside a declared one.
        cache = "\n  = note: rust-lld: error: undefined symbol: anon.3f9c2d1e8a7b6c5d.14.llvm.9182736455463728190"
        self.assertTrue(port.fails_by_itself(link + cache, declared))
        self.assertTrue(port.fails_by_itself(link + cache + "\nrust-lld: error: undefined symbol: dl_angle_to_sphere_edge_degrees", declared))

    def test_a_commit_subject_is_the_agents_line_only_in_the_form_asked_for(self):
        fallback = "its contract pinned by tests; the code already matched"
        good = {"commit": "A resize keeps live rows and fills new ones from the preset (0x007AF2E0)."}
        self.assertEqual(port.subject("PartyTactics::ResizeEntries", "0x007AF2E0", good, fallback),
                         "PartyTactics::ResizeEntries 0x007AF2E0: A resize keeps live rows and fills new ones from the preset (0x007AF2E0)")
        again = {"commit": "F 0x1: Tests pin its name, the same each call"}  # the function given a second time
        self.assertEqual(port.subject("F", "0x1", again, fallback), "F 0x1: Tests pin its name, the same each call")
        for bad in ("I added seven ResizeEntries tests to the mod tests", "", "x" * (port.SUBJECT + 1), "Tests for my port of the resize"):
            self.assertTrue(port.subject("F", "0x1", {"commit": bad}, fallback).endswith(": " + fallback), bad)

    def test_a_functions_home_is_the_file_that_cites_it_most_and_a_file_of_tests_only_when_no_other_does(self):
        with tempfile.TemporaryDirectory() as d:
            for path, text in (("crates/core/src/interface.rs", "/// See 0x0047DAC0.\n// 0x0047DAC01 is another address\n"),
                               ("crates/core/src/interface/functions.rs", "/// 0x0047DAC0\nfn a() {}\n// 0x0047DAC0, slot\n"),
                               ("crates/core/src/interface/tests.rs", "// 0x0047DAC0\n" * 5 + "// 0x00401000\n")):
                os.makedirs(os.path.dirname(os.path.join(d, path)), exist_ok=True)
                with open(os.path.join(d, path), "w") as f:
                    f.write(text)
            port.sh("git", "init", "-q", cwd=d)
            port.sh("git", "add", "-A", cwd=d)
            self.assertEqual(port.home_file("0x0047DAC0", d), "crates/core/src/interface/functions.rs")
            self.assertEqual(port.home_file("0x00401000", d), "crates/core/src/interface/tests.rs")
            self.assertIsNone(port.home_file("0x00402000", d))
            self.assertEqual(port.home_file("0x0047DAC01", d), "crates/core/src/interface.rs")
            # A prefix of a longer address (0x0047DAC) must not match 0x0047DAC0.
            self.assertIsNone(port.home_file("0x0047DAC", d))

    def test_a_commit_body_is_the_contract_and_what_was_left(self):
        a = {"commit": "", "contract": [{"behaviour": "A count of zero\n  clears the rows.", "test": "t"}],
             "left": [{"address": "0x007AF300", "reason": "the allocator's own bookkeeping"}]}
        self.assertEqual(port.message("F", "0x1", a, "ported").splitlines(),
                         ["F 0x1: ported", "", "Contract:", "- A count of zero clears the rows.", "", "Left unported:",
                          "- 0x007AF300: the allocator's own bookkeeping"])

    def batch_check_with(self, clippy_rc, clippy_out, lint_rc=0, rules_rc=0):
        """batch_check over fakes: which cargo commands ran, in order, and its answer."""
        calls = []

        def cargo(*args, cwd=None, env=None):
            calls.append(args[0] if "--fix" not in args else "clippy --fix")
            return (clippy_rc, clippy_out) if args[0] == "clippy" else (0, "")

        def sh(*args, cwd=None):
            if "lint.py" in " ".join(args):
                calls.append("lint")
                return lint_rc, "a lint flag" if lint_rc else ""
            if "rules.py" in " ".join(args):
                calls.append("rules")
                return rules_rc, "rules: adds #[allow(x)] in crates/core/src/x.rs" if rules_rc else ""
            return 0, "diff --git a/crates/core/src/x.rs b/crates/core/src/x.rs\n+a\n"

        def run_tests(wt, env, tests):
            calls.append("tests")
            return []

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, cargo=cargo, sh=sh, run_tests=run_tests, commit=lambda wt, env, message: None):
            why = port.batch_check(d, {}, os.path.join(d, "log"), [], "base")
        return calls, why

    def test_the_batch_check_runs_the_cheapest_first_and_builds_no_test_over_code_that_does_not_compile(self):
        calls, why = self.batch_check_with(101, "error[E0425]: cannot find value `x`\n  --> crates/core/src/x.rs:1:1\n")
        self.assertEqual(calls, ["lint", "rules", "clippy"])
        self.assertIn("does not compile", why)
        self.assertIn("crates/core/src/x.rs:1:1", why)

    def test_a_warning_is_a_finding_but_the_tests_still_run(self):
        calls, why = self.batch_check_with(0, "warning: unused variable: `y`\n  --> crates/core/src/x.rs:2:9\n"
                                              "warning: `paragon-core` (lib) generated 1 warning\n")
        self.assertEqual(calls, ["lint", "rules", "clippy", "tests"])
        self.assertIn("unused variable", why)
        self.assertNotIn("generated 1 warning", why)

    def test_a_suppression_is_refused_at_the_batch_not_first_at_the_train(self):
        calls, why = self.batch_check_with(0, "", rules_rc=1)
        self.assertEqual(calls, ["lint", "rules", "clippy", "tests"])
        self.assertIn("adds #[allow(x)] in crates/core/src/x.rs", why)

    def test_a_lint_flag_stops_neither_clippy_nor_the_tests(self):
        calls, why = self.batch_check_with(0, "", lint_rc=1)
        self.assertEqual(calls, ["lint", "rules", "clippy", "tests"])
        self.assertIn("a lint flag", why)

    def test_a_batch_that_touches_the_app_has_the_app_linted(self):
        linted = []

        def cargo(*args, cwd=None, env=None):
            if args[0] == "clippy":
                linted.append(" ".join(args[args.index("-p") + 1:][:1] + args[args.index("--all-targets") + 1:]))
            return 0, ""

        diff = "diff --git a/crates/paragon/src/creature/gore.rs b/crates/paragon/src/creature/gore.rs\n+a\n"
        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, cargo=cargo, sh=lambda *a, cwd=None: (0, "" if "lint.py" in " ".join(a) or "rules.py" in " ".join(a) else diff),
                run_tests=lambda wt, env, tests: []):
            port.batch_check(d, {}, os.path.join(d, "log"), [], "base")
        self.assertEqual(linted, ["paragon-core", "paragon --features remote"])

    def test_a_batch_that_touches_the_interface_crate_has_it_linted(self):
        linted = []

        def cargo(*args, cwd=None, env=None):
            if args[0] == "clippy":
                linted.append(" ".join(args[args.index("-p") + 1:][:1] + args[args.index("--all-targets") + 1:]))
            return 0, ""

        diff = "diff --git a/crates/paragon-gui/src/pointer.rs b/crates/paragon-gui/src/pointer.rs\n+a\n"
        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, cargo=cargo, sh=lambda *a, cwd=None: (0, "" if "lint.py" in " ".join(a) or "rules.py" in " ".join(a) else diff),
                run_tests=lambda wt, env, tests: []):
            port.batch_check(d, {}, os.path.join(d, "log"), [], "base")
        self.assertEqual(linted, ["paragon-core", "paragon-gui --features ruffle"])  # player.rs is behind `ruffle`

    def test_the_files_of_a_diff(self):
        self.assertEqual(port.files_of("diff --git a/crates/core/src/x.rs b/crates/core/src/x.rs\n+a\n"), ["crates/core/src/x.rs"])

    def landed_with(self, runner, batch, records, queued=True):
        """The landing check over a batch record and its functions' records, in a temporary folder: which records stand."""
        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "RECORDS", d):
            b = {"batch": batch, "functions": list(records), "commits": ["c"], "queued": True}
            if queued:
                b["queued_at"] = 1.0
            with open(os.path.join(d, batch + ".batch.json"), "w", encoding="utf-8") as f:
                json.dump(b, f)
            for addr, rec in records.items():
                os.makedirs(os.path.join(d, addr))
                with open(os.path.join(d, addr, "record.json"), "w", encoding="utf-8") as f:
                    json.dump(rec, f)
            port.landings(runner)
            standing = {a for a in records if os.path.exists(os.path.join(d, a, "record.json"))}
            return standing, json.load(open(os.path.join(d, batch + ".batch.json"), encoding="utf-8")).get("result")

    def test_a_dropped_batch_sets_its_functions_aside(self):
        runner = "train [b6-1 b7-1 ]: NOT PUSHED (x.log)\n  failing batch: b6-1 (its files are in the errors)\n"
        recs = {"0x00000001": {"batch": "b6-1"}, "0x00000002": {"batch": "b6-1"}, "0x00000003": {"batch": "b5-0"}}
        self.assertEqual(self.landed_with(runner, "b6-1", recs), ({"0x00000003"}, "dropped"))

    def test_a_skipped_commit_sets_aside_only_the_function_whose_record_holds_it(self):
        runner = "train [b2-1 b3-1 ]: PUSHED SKIPPED aaaaaaaa11 SKIPPED cccccccc33 (x.log)\n"
        recs = {"0x00000001": {"batch": "b2-1", "agents": [{"commits": ["aaaaaaaa11112222"]}]},
                "0x00000002": {"batch": "b2-1", "agents": [{"commits": ["bbbbbbbb"]}]}}
        # cccccccc33 is in no record: a carried copy, ignored.
        self.assertEqual(self.landed_with(runner, "b2-1", recs), ({"0x00000002"}, "landed"))

    def test_a_batch_no_train_has_settled_waits_and_one_queued_before_the_check_is_left(self):
        recs = {"0x00000001": {"batch": "b1-1"}}
        self.assertEqual(self.landed_with("train [b1-1 ]: NOT PUSHED (x.log)\n", "b1-1", recs), ({"0x00000001"}, None))
        dropped = "  failing batch: b1-1 (taken off the queue)\n"
        self.assertEqual(self.landed_with(dropped, "b1-1", recs, queued=False), ({"0x00000001"}, None))

    def test_a_files_next_batch_waits_while_its_file_is_held(self):
        files = lambda addrs: {a[0] for a in addrs}  # here an address's first letter is its Rust file
        batches = [["x3"], ["y1", "z1"], ["x4"]]
        self.assertEqual(port.take(batches, {"x"}, files), ["y1", "z1"])  # x is at work, or its last batch not landed
        self.assertIsNone(port.take(batches, {"x", "y", "z"}, files))
        self.assertEqual(port.take(batches, {"y", "z"}, files), ["x3"])
        self.assertEqual(batches, [["x4"]])

    def test_a_follower_waits_for_its_predecessors_landing_then_begins_on_master(self):
        """No carry: x.rs's second batch begins only once the first is landed or dropped, and on master as it then is."""
        home = {"0x00000011": "x.rs", "0x00000012": "x.rs"}
        began, asked, landed = [], [], set()

        def run_batch(addrs, k, model, judge, start):
            began.append((addrs, start, set(landed)))
            return "batch of " + addrs[0]

        def settled(name):  # the train lands the batch the second time the run looks
            asked.append(name)
            if asked.count(name) >= 2:
                landed.add(name)
            return name in landed

        masters = iter(["master at the first", "master after the first landed"])
        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, RECORDS=d, PAIRS_FILE=os.path.join(d, "pairs.txt"), BASE=["base"], run_batch=run_batch,
                settled=settled, master_now=lambda: next(masters), WAIT_LANDING=0, landings=lambda runner=None: None,
                home_file=lambda addr, repo: home[addr], sh=lambda *cmd, **kw: (0, "")):
            port.cmd_run(argparse.Namespace(addr=sorted(home), pairs=2, batch=1, model="m", judge="j", budget=None))
        self.assertEqual([(a, s) for a, s, _ in began], [(["0x00000011"], "master at the first"),
                                                       (["0x00000012"], "master after the first landed")])
        self.assertIn("batch of 0x00000011", began[1][2], "the follower began after its predecessor was settled")

    def test_a_run_keeps_one_file_in_one_batch_at_a_time(self):
        """Five functions of x.rs, two of y.rs and one of z.rs, in batches of two over three pairs, the batch faked."""
        home = {"0x00000011": "x.rs", "0x00000012": "x.rs", "0x00000013": "x.rs", "0x00000014": "x.rs", "0x00000015": "x.rs",
                "0x00000021": "y.rs", "0x00000022": "y.rs", "0x00000031": "z.rs"}
        began, at_work, shared, lock = [], [], [], threading.Lock()

        def run_batch(addrs, k, model, judge, start):
            mine = {home[x] for x in addrs}
            with lock:
                shared.extend(mine & f for f in at_work if mine & f)
                at_work.append(mine)
                began.append((addrs, start))
            time.sleep(0.05)
            with lock:
                at_work.remove(mine)
            return "end of " + addrs[-1]

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, RECORDS=d, PAIRS_FILE=os.path.join(d, "pairs.txt"), BASE=["base"], run_batch=run_batch, settled=lambda n: True, master_now=lambda: "base",
                home_file=lambda addr, repo: home[addr],
                sh=lambda *cmd, **kw: (0, "")):
            port.cmd_run(argparse.Namespace(addr=sorted(home, reverse=True), pairs=3, batch=2, model="m", judge="j", budget=None))
        self.assertEqual(shared, [])
        self.assertEqual(sorted(began), [
            (["0x00000011", "0x00000012"], "base"), (["0x00000013", "0x00000014"], "base"),
            (["0x00000015"], "base"), (["0x00000021", "0x00000022"], "base"), (["0x00000031"], "base")])


    def test_files_go_in_the_order_the_run_was_given_not_by_path(self):
        """The run's priority (AI first) was lost when the list was sorted by path: a file goes where its first function
        stands in the list given."""
        home = {"0x00000001": "crates/core/src/zz_ai.rs", "0x00000002": "crates/core/src/aa_gui.rs",
                "0x00000003": "crates/core/src/zz_ai.rs"}
        began = []

        def run_batch(addrs, k, model, judge, start):
            began.append(addrs)
            return "end of " + addrs[-1]

        with tempfile.TemporaryDirectory() as d, mock.patch.multiple(
                port, RECORDS=d, PAIRS_FILE=os.path.join(d, "pairs.txt"), BASE=["base"], run_batch=run_batch, settled=lambda n: True, master_now=lambda: "base",
                home_file=lambda addr, repo: home[addr],
                sh=lambda *cmd, **kw: (0, "")):
            port.cmd_run(argparse.Namespace(addr=["0x00000001", "0x00000002", "0x00000003"], pairs=1, batch=2,
                                            model="m", judge="j", budget=None))
        self.assertEqual(began, [["0x00000001", "0x00000003"], ["0x00000002"]])


    def test_the_pair_count_is_read_again_between_batches(self):
        """Raised, more pairs start at the next free moment; lowered, a pair above it finishes its batch and takes no
        other (the 6-to-9 change of 2026-11-14 restarted the run)."""
        home = {"0x%08X" % i: "crates/core/src/f%d.rs" % i for i in range(1, 9)}
        started, at_once, lock = [], [], threading.Lock()
        working = []

        def run_batch(addrs, k, model, judge, start):
            with lock:
                working.append(k)
                started.append(k)
                at_once.append(len(working))
            time.sleep(0.05)
            with lock:
                working.remove(k)
            return "end of " + addrs[-1]

        with tempfile.TemporaryDirectory() as d:
            pairs = os.path.join(d, "pairs.txt")
            with open(pairs, "w", encoding="utf-8") as f:
                f.write("1\n")
            real_wait = concurrent.futures.wait
            calls = []

            def wait(fs, timeout=None, return_when=None):
                calls.append(1)
                if len(calls) == 2:  # after the first batch began: the count raised to 3
                    with open(pairs, "w", encoding="utf-8") as f:
                        f.write("3\n")
                return real_wait(fs, timeout=timeout, return_when=return_when)

            with mock.patch.multiple(port, RECORDS=d, PAIRS_FILE=pairs, BASE=["base"], run_batch=run_batch, settled=lambda n: True, master_now=lambda: "base",
                                     home_file=lambda addr, repo: home[addr], sh=lambda *cmd, **kw: (0, "")), \
                    mock.patch.object(port.concurrent.futures, "wait", wait):
                port.cmd_run(argparse.Namespace(addr=sorted(home), pairs=1, batch=1, model="m", judge="j", budget=None))
        self.assertEqual(started[0], 1)
        self.assertEqual(max(started), 3, "pairs 2 and 3 joined once the count was raised")
        self.assertLessEqual(max(at_once), 3)

    def test_a_lowered_count_lets_the_extra_pairs_finish_and_take_no_other(self):
        home = {"0x%08X" % i: "crates/core/src/f%d.rs" % i for i in range(1, 9)}
        started, lock = [], threading.Lock()

        def run_batch(addrs, k, model, judge, start):
            with lock:
                started.append(k)
            time.sleep(0.05)
            return "end of " + addrs[-1]

        with tempfile.TemporaryDirectory() as d:
            pairs = os.path.join(d, "pairs.txt")
            with open(pairs, "w", encoding="utf-8") as f:
                f.write("3\n")
            real_wait = concurrent.futures.wait
            calls = []

            def wait(fs, timeout=None, return_when=None):
                calls.append(1)
                if len(calls) == 1:  # three batches at work: the count lowered to 1
                    with open(pairs, "w", encoding="utf-8") as f:
                        f.write("1\n")
                return real_wait(fs, timeout=timeout, return_when=return_when)

            with mock.patch.multiple(port, RECORDS=d, PAIRS_FILE=pairs, BASE=["base"], run_batch=run_batch, settled=lambda n: True, master_now=lambda: "base",
                                     home_file=lambda addr, repo: home[addr], sh=lambda *cmd, **kw: (0, "")), \
                    mock.patch.object(port.concurrent.futures, "wait", wait):
                port.cmd_run(argparse.Namespace(addr=sorted(home), pairs=3, batch=1, model="m", judge="j", budget=None))
        self.assertEqual(sorted(started[:3]), [1, 2, 3], "three at work before the change")
        self.assertEqual(set(started[3:]), {1}, "after it, only pair 1 takes batches")
        self.assertEqual(len(started), 8, "every batch still ran")

    def test_a_missing_pairs_file_takes_the_start_value(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "PAIRS_FILE", os.path.join(d, "p.txt")):
            self.assertEqual(port.pairs_now(6), 6)
            self.assertEqual(open(port.PAIRS_FILE, encoding="utf-8").read().strip(), "6")
            with open(port.PAIRS_FILE, "w", encoding="utf-8") as f:
                f.write("40")
            self.assertEqual(port.pairs_now(6), port.MAX_PAIRS)


NL = chr(10)
TESTS_OF = "fn go() {}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn there_before() {}\n}\n"


class JudgeSetting(unittest.TestCase):
    def test_a_model_carries_its_own_effort(self):
        """The judge as "opus:xhigh": the porters' model at another effort (Fable ran out, 2026-11-14)."""
        seen = []

        def run(cmd, stdout=None, **kw):
            seen.append(cmd)
            stdout.write('{"type":"result","structured_output":{"verdict":"same"},"num_turns":1}\n')
            return mock.Mock(returncode=0)

        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "STOP", []), mock.patch.object(port.subprocess, "run", run):
            port.ask("p", d, {}, "opus:xhigh", os.path.join(d, "j.jsonl"))
            port.ask("p", d, {}, "opus", os.path.join(d, "a.jsonl"))
        self.assertEqual(seen[0][seen[0].index("--model") + 1], "opus")
        self.assertEqual(seen[0][seen[0].index("--effort") + 1], "xhigh")
        self.assertEqual(seen[1][seen[1].index("--effort") + 1], port.EFFORT)

    def test_the_judge_file_overrides_the_default(self):
        with tempfile.TemporaryDirectory() as d:
            f = os.path.join(d, "judge.txt")
            with mock.patch.object(port, "JUDGE_FILE", f):
                self.assertEqual(port.judge_now("fable"), "fable")
                with open(f, "w", encoding="utf-8") as h:
                    h.write("opus:xhigh\n")
                self.assertEqual(port.judge_now("fable"), "opus:xhigh")


class Held(unittest.TestCase):
    def test_a_held_batchs_records_are_set_aside_and_an_earlier_runs_kept(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "RECORDS", d):
            for addr, batch in (("0x00000001", "b1"), ("0x00000002", "b1"), ("0x00000003", "earlier")):
                os.makedirs(os.path.join(d, addr))
                with open(os.path.join(d, addr, "record.json"), "w", encoding="utf-8") as h:
                    json.dump({"address": addr, "batch": batch, "outcome": "changed"}, h)
            port.release_held("b1", ["0x00000001", "0x00000002", "0x00000003"])
            self.assertIsNone(port.record("0x00000001"))
            self.assertIsNone(port.record("0x00000002"))
            self.assertEqual(port.record("0x00000003")["batch"], "earlier")


class RetryFailed(unittest.TestCase):
    def test_a_failed_function_is_listed_again_once(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "RECORDS", d):
            def write(addr, outcome):
                os.makedirs(os.path.join(d, addr), exist_ok=True)
                with open(os.path.join(d, addr, "record.json"), "w", encoding="utf-8") as h:
                    json.dump({"address": addr, "batch": "b1", "outcome": outcome}, h)
            write("0x00000001", "failed")
            write("0x00000002", "changed")
            port.retry_failed("b1", ["0x00000001", "0x00000002"])
            self.assertIsNone(port.record("0x00000001"))
            self.assertEqual(port.record("0x00000002")["outcome"], "changed")
            write("0x00000001", "failed")  # failed again on its retry: kept
            port.retry_failed("b1", ["0x00000001"])
            self.assertEqual(port.record("0x00000001")["outcome"], "failed")


class UsageLimit(unittest.TestCase):
    def test_an_allowed_rate_limit_event_is_not_a_limit(self):
        allowed = '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"seven_day"}}'
        rejected = '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"seven_day"}}'
        self.assertIsNone(port.cut_short({}, allowed))
        self.assertEqual(port.cut_short({}, rejected), "a usage limit was hit")
        self.assertEqual(port.cut_short({}, "You've hit your weekly limit"), "a usage limit was hit")


class Decided(unittest.TestCase):
    def test_not_needed_and_replaced_are_skipped_left_is_not(self):
        """The ledger's settled functions are neither listed nor run (the rule of 2026-11-07); one left for later is."""
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "dev"))
            with open(os.path.join(d, "dev", "ledger_notes.csv"), "w", encoding="utf-8") as h:
                h.write('gog,decision,note\n0x00401000,not-needed,"a"\n0x00402000,replaced,"b"\n0x00403000,left,"c"\n')
            with mock.patch.object(port, "REPO", d):
                self.assertEqual(port.decided(), {0x401000, 0x402000})


class NoStart(unittest.TestCase):
    def test_an_agent_that_never_starts_stops_the_run_not_its_function(self):
        """0xC0000142, an empty log and no result: the machine failing (1,244 functions were recorded cannot)."""
        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "STOP", []), mock.patch.object(
                port.subprocess, "run", return_value=mock.Mock(returncode=3221225794)):
            answer = port.ask("p", d, {}, "m", os.path.join(d, "a1.port.jsonl"))[0]
            self.assertIn("could not start", port.STOP[0])
            self.assertEqual(answer["verdict"], "cannot")

    def test_an_agent_that_answered_does_not_stop_the_run(self):
        with tempfile.TemporaryDirectory() as d, mock.patch.object(port, "STOP", []):
            log = os.path.join(d, "a1.port.jsonl")

            def run(cmd, stdout=None, **kw):
                stdout.write('{"type":"result","structured_output":{"verdict":"ported"},"num_turns":3}\n')
                return mock.Mock(returncode=0)

            with mock.patch.object(port.subprocess, "run", run):
                port.ask("p", d, {}, "m", log)
            self.assertEqual(port.STOP, [])


class OntoMaster(unittest.TestCase):
    """onto_master over a real repository: master gains a commit while the batch's commit was written on the old base."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.d = self.tmp.name
        self.addCleanup(self.tmp.cleanup)
        self.git("init", "-q")
        for k, v in (("user.name", "t"), ("user.email", "t@t"), ("core.autocrlf", "false")):
            self.git("config", k, v)
        self.write("crates/core/src/x.rs", TESTS_OF)
        self.base = self.commit("base")

    def git(self, *a):
        return port.sh("git", *a, cwd=self.d)[1].strip()

    def write(self, rel, text):
        path = os.path.join(self.d, *rel.split("/"))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)

    def read(self, rel):
        with open(os.path.join(self.d, *rel.split("/")), encoding="utf-8") as f:
            return f.read()

    def commit(self, msg):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", msg)
        return self.git("rev-parse", "HEAD")

    def test_commit_formats_only_the_files_it_changed(self):
        """Not `cargo fmt --all` (23 to 27 s after every function): rustfmt on the changed files alone."""
        self.write("crates/core/src/untouched.rs", "fn   untouched( ) {}\n")
        self.commit("an unformatted file nobody edits")
        self.write("crates/core/src/x.rs", "fn   edited( ) {}\n")
        self.assertTrue(port.commit(self.d, dict(os.environ), "the edit"))
        self.assertEqual(self.read("crates/core/src/x.rs"), "fn edited() {}\n")
        self.assertEqual(self.read("crates/core/src/untouched.rs"), "fn   untouched( ) {}\n")

    def master(self, rel, text):
        """Master's new commit, on the base; the worktree goes back to the base."""
        self.write(rel, text)
        m = self.commit("master gains")
        self.git("checkout", "-q", "--detach", self.base)
        return m

    def batch(self, rel, text, session="s1"):
        """The batch's one function, its commit on the base."""
        self.write(rel, text)
        return {"0x1": {"commits": [self.commit("0x1: its port")], "session": session, "slot": "a1", "folder": self.d,
                        "model": "m", "failed": None}}

    def onto(self, m, results, ask=lambda *a, **k: None):
        with mock.patch.multiple(port, fetch=lambda wt: m, ask=ask):
            return port.onto_master(self.d, {}, [results], "m", os.path.join(self.d, "log"))

    def test_a_clean_rebase_reads_the_commits_again(self):
        m = self.master("crates/core/src/y.rs", "fn y() {}\n")
        results = self.batch("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let _ = 1; }"))
        old = results["0x1"]["commits"][0]
        self.assertEqual(self.onto(m, results), m)
        new = results["0x1"]["commits"]
        self.assertEqual(len(new), 1)
        self.assertNotEqual(new[0], old)
        self.assertEqual(self.git("rev-parse", new[0] + "~1"), m)
        self.assertIsNone(results["0x1"]["failed"])

    def test_two_appends_to_one_test_module_are_kept_both(self):
        add = lambda name: TESTS_OF.replace("    fn there_before() {}\n", "    fn there_before() {}\n\n    #[test]\n    fn %s() {}\n" % name)
        m = self.master("crates/core/src/x.rs", add("master_s"))
        results = self.batch("crates/core/src/x.rs", add("the_batchs"))
        self.onto(m, results)
        text = self.read("crates/core/src/x.rs")
        self.assertIn("fn master_s()", text)
        self.assertIn("fn the_batchs()", text)
        self.assertEqual(len(results["0x1"]["commits"]), 1)

    def test_a_real_conflict_goes_to_the_session_that_wrote_the_commit(self):
        m = self.master("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let a = 1; }"))
        results = self.batch("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let b = 2; }"))
        asked = []

        def ask(prompt, wt, env, model, log, session=None, *rest, **kw):
            asked.append(session)
            self.write("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let a = 1; let b = 2; }"))

        self.onto(m, results, ask)
        self.assertEqual(asked, ["s1"])
        self.assertEqual(len(results["0x1"]["commits"]), 1)
        self.assertIsNone(results["0x1"]["failed"])
        self.assertIn("let a = 1; let b = 2;", self.read("crates/core/src/x.rs"))

    def test_a_conflict_left_unresolved_fails_its_function_and_drops_its_commit(self):
        m = self.master("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let a = 1; }"))
        results = self.batch("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let b = 2; }"))
        self.onto(m, results)  # the session answers and leaves the markers
        self.assertEqual(results["0x1"]["commits"], [])
        self.assertIn("conflicts with master", results["0x1"]["failed"])
        self.assertEqual(self.git("rev-parse", "HEAD"), m)

    def test_a_commit_master_already_holds_is_dropped(self):
        same = TESTS_OF.replace("fn go() {}", "fn go() { let a = 1; }")
        m = self.master("crates/core/src/x.rs", same)
        results = self.batch("crates/core/src/x.rs", same)
        self.onto(m, results)
        self.assertEqual(results["0x1"]["commits"], [])
        self.assertIsNone(results["0x1"]["failed"])
        self.assertEqual(self.git("rev-parse", "HEAD"), m)


    def test_a_pick_that_cannot_begin_fails_its_function_and_is_not_taken_for_an_empty_one(self):
        m = self.master("crates/core/src/y.rs", "fn y() {}" + NL)
        results = self.batch("crates/core/src/new.rs", "fn new() {}" + NL)
        real = port.sh

        def sh(*cmd, **kw):  # an untracked file in the way: git refuses the pick before it begins
            if "cherry-pick" in cmd and not any(a.startswith("--") for a in cmd[cmd.index("cherry-pick") + 1:]):
                self.write("crates/core/src/new.rs", "in the way" + NL)
            return real(*cmd, **kw)

        with mock.patch.object(port, "sh", sh):
            self.onto(m, results)
        self.assertEqual(results["0x1"]["commits"], [])
        self.assertIn("could not be picked", results["0x1"]["failed"])

    def test_a_resolutions_edit_in_another_file_lands_in_the_commit(self):
        self.write("crates/core/src/caller.rs", "fn caller() { go(); }" + NL)
        self.base = self.commit("a caller")
        m = self.master("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let a = 1; }"))
        results = self.batch("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let b = 2; }"))

        def ask(*a, **k):
            self.write("crates/core/src/x.rs", TESTS_OF.replace("fn go() {}", "fn go() { let a = 1; let b = 2; }"))
            self.write("crates/core/src/caller.rs", "fn caller() { go(); go(); }" + NL)

        self.onto(m, results, ask)
        self.assertEqual(len(results["0x1"]["commits"]), 1)
        changed = self.git("show", "--name-only", "--format=", results["0x1"]["commits"][0]).split()
        self.assertIn("crates/core/src/caller.rs", changed)
        self.assertEqual(self.git("status", "--porcelain", "--untracked-files=no"), "")


if __name__ == "__main__":
    unittest.main()
