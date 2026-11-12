"""Tests of the inference register and its lint rules (no Ghidra, no network): python -m unittest discover tools/chain"""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import inferences  # noqa: E402
import lint  # noqa: E402

RS = "crates/x/src/lib.rs"
HEAD = "diff --git a/%s b/%s\n--- a/%s\n+++ b/%s\n" % (RS, RS, RS, RS)
CSV = "diff --git a/dev/inferences.csv b/dev/inferences.csv\n--- a/dev/inferences.csv\n+++ b/dev/inferences.csv\n"


RUNTIME = "runtime-state: eluvian creature.facing"


def row(gog, statement, read, file=RS):
    return "%s,%s,%s,%s" % (gog, file, statement, read)


class Lint(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.cache = os.path.join(self.tmp.name, "cache")
        os.makedirs(os.path.join(self.cache, "exe"))
        self.addrs = os.path.join(self.tmp.name, "addresses.csv")
        with open(self.addrs, "w", encoding="utf-8") as f:
            f.write("kind,gog-1.05\nfunction,0x00500000\nfunction,0x00600000\n")
        self.old = {k: os.environ.get(k) for k in ("CHAIN_CACHE", "ADDRLIB_CSV")}
        os.environ["CHAIN_CACHE"], os.environ["ADDRLIB_CSV"] = self.cache, self.addrs
        self.addCleanup(self.restore)
        self.tree = os.path.join(self.tmp.name, "tree")
        os.makedirs(os.path.join(self.tree, "dev"))

    def restore(self):
        for k, v in self.old.items():
            os.environ.pop(k, None) if v is None else os.environ.__setitem__(k, v)

    def register(self, *rows):
        with open(os.path.join(self.tree, "dev", "inferences.csv"), "w", encoding="utf-8") as f:
            f.write("gog,file,statement,read\n" + "".join(r + "\n" for r in rows))

    def reading(self, addr, **kw):
        import json
        with open(os.path.join(self.cache, "exe", addr + ".json"), "w", encoding="utf-8") as f:
            json.dump(dict({"readings": 2}, **kw), f)

    def run_lint(self, text):
        p = os.path.join(self.tmp.name, "p.diff")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        return lint.lint(p, tree=self.tree, ghidra=False)

    def added(self, *lines):
        return HEAD + "@@ -0,0 +1,%d @@\n" % len(lines) + "".join("+%s\n" % l for l in lines)

    def test_a_registered_inferred_line_passes(self):
        self.register(row("0x00500000", "that the byte starts on", "seed"))
        self.assertEqual(self.run_lint(self.added("// INFERRED: that the byte  starts ON")), [])

    def test_an_unregistered_inferred_line_fails_with_the_message(self):
        self.register()
        flags = self.run_lint(self.added("// INFERRED: that the byte starts on"))
        self.assertEqual([k for _, _, k, _ in flags], ["INFERRED"])
        self.assertIn("an inference is allowed when registered: add the row to dev/inferences.csv; "
                      "if a reading can settle it, read it instead", flags[0][3])

    def test_a_row_added_for_an_unread_function_is_refused(self):
        r = row("0x00500010", "that x (0x00500020)", RUNTIME)
        patch = self.added("// INFERRED: that x (0x00500020)") + CSV + "@@ -0,0 +1 @@\n+" + r + "\n"
        self.register(r)
        flags = self.run_lint(patch)
        self.assertEqual([k for _, _, k, _ in flags], ["INFERENCE-UNREAD"])
        self.assertIn("chain.py sweep <runs>/read-<tag>-<n> --from-file <file>", flags[0][3])
        self.reading("0x00500000")  # the instruction's function, reconciled
        self.assertEqual(self.run_lint(patch), [])

    def new_row(self, statement, read, gog="0x00500010"):
        r = row(gog, statement, read)
        self.register(r)
        self.reading("0x00500000")  # reconciled: only the read column is judged
        return [(k, m) for _, _, k, m in self.run_lint(CSV + "@@ -0,0 +1 @@\n+" + r + "\n")]

    def facts(self, addr, *callees):
        import json
        os.makedirs(os.path.join(self.cache, "facts"), exist_ok=True)
        with open(os.path.join(self.cache, "facts", addr + ".json"), "w", encoding="utf-8") as f:
            json.dump({"value": {"callees": [{"name": c, "external": ".DLL::" in c} for c in callees]}}, f)

    def test_runtime_state_with_an_address_and_an_observation_passes(self):
        self.assertEqual(self.new_row("the slot read at 0x00500044 is set", RUNTIME), [])
        self.assertEqual(self.new_row("the slot read at 0x00500044 is set", "runtime-state: creature facing"), [])

    def test_runtime_state_without_an_address_or_an_observation_fails(self):
        self.assertEqual([k for k, _ in self.new_row("the slot is set", RUNTIME)], ["INFERENCE-READ"])
        self.assertEqual([k for k, _ in self.new_row("the slot at 0x00500044", "runtime-state:")], ["INFERENCE-READ"])
        self.assertEqual([k for k, _ in self.new_row("the slot at 0x00500044", "runtime-state: creature")], ["INFERENCE-READ"])
        # a data address (0x00C...) beyond the code is not an instruction: 0x00[4-9A-F] only
        self.assertEqual([k for k, _ in self.new_row("the slot at 0x00100044", RUNTIME)], ["INFERENCE-READ"])

    def test_external_passes_only_when_the_function_calls_that_import(self):
        read = "external: kernel32!GetTickCount"
        missing = self.new_row("a tick", read)
        self.assertIn("read it first", missing[0][1])
        self.facts("0x00500000", "Foo::Bar")
        self.assertIn("does not call kernel32!GetTickCount", self.new_row("a tick", read)[0][1])
        self.facts("0x00500000", "Foo::Bar", "KERNEL32.DLL::GetTickCount")
        self.assertEqual(self.new_row("a tick", read), [])
        self.assertEqual(self.new_row("a tick", "external: Kernel32.dll!gettickcount"), [])
        self.assertEqual(len(self.new_row("a tick", "external: user32!GetTickCount")), 1)  # another DLL's

    def test_external_names_a_cplusplus_method_or_a_decorated_import_as_the_facts_do(self):
        self.facts("0x00500000", "Foo::Bar", "FMODEX.DLL::FMOD::DSP::setParameter", "FMOD_EVENT.DLL::_FMOD_EventSystem_Create@4")
        self.assertEqual(self.new_row("a mix", "external: fmodex.dll!FMOD::DSP::setParameter"), [])
        self.assertEqual(self.new_row("a mix", "external: fmod_event.dll!_FMOD_EventSystem_Create@4"), [])
        self.assertEqual(len(self.new_row("a mix", "external: fmodex.dll!FMOD::DSP::getParameter")), 1)

    def vtable_facts(self, ins, prev):
        import json
        self.facts("0x00500000", "Foo::Bar")
        path = os.path.join(self.cache, "facts", "0x00500000.json")
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"value": {"callees": [], "indirect": [{"site": "0x00500010", "ins": ins, "prev": prev}]}}, f)

    VTABLE = "external: fmod_event.dll!FMOD::EventSystem::getEvent (vtable +0x48)"

    def test_external_through_a_vtable_passes_for_the_slot_in_the_cited_sites_frame(self):
        self.vtable_facts("CALL EAX", ["MOV EAX,dword ptr [ECX + 0x48]"])
        self.assertEqual(self.new_row("a lookup called at 0x00500010", self.VTABLE), [])
        # a slot that is not the one named fails
        self.assertEqual(len(self.new_row("a lookup called at 0x00500010", self.VTABLE.replace("0x48", "0x64"))), 1)

    def test_external_through_a_vtable_passes_for_the_slot_in_the_calls_operand(self):
        self.vtable_facts("CALL dword ptr [EDX + 0x48]", [])
        self.assertEqual(self.new_row("a lookup called at 0x00500010", self.VTABLE), [])

    def test_external_through_a_vtable_fails_for_a_stack_base(self):
        self.vtable_facts("CALL EAX", ["MOV EAX,dword ptr [ESP + 0x48]"])
        self.assertEqual(len(self.new_row("a lookup called at 0x00500010", self.VTABLE)), 1)
        self.vtable_facts("CALL dword ptr [EBP + 0x48]", [])
        self.assertEqual(len(self.new_row("a lookup called at 0x00500010", self.VTABLE)), 1)

    def test_external_through_a_vtable_fails_when_the_slot_is_at_another_site_than_the_cited_one(self):
        self.vtable_facts("CALL EAX", ["MOV EAX,dword ptr [ECX + 0x48]"])
        self.assertEqual(len(self.new_row("a lookup called at 0x00500020", self.VTABLE)), 1)
        self.assertEqual(len(self.new_row("a lookup with no site cited", self.VTABLE)), 1)

    def test_any_other_read_fails_with_the_message_naming_the_function(self):
        for read in ("fn read", "settled by 0x00500000", "", "seed-ish"):
            flags = self.new_row("that x", read)
            self.assertEqual([k for k, _ in flags], ["INFERENCE-READ"], read)
            self.assertIn("read the decompile in facts\\0x00500000.json and settle it before READY; a game-file value is "
                          "read from the install, a script's behaviour from the script, a wrong decompile is a database "
                          "fix for addr-lib-agent", flags[0][1])

    def test_a_new_seed_row_is_refused(self):
        patch = CSV + "@@ -0,0 +1 @@\n+" + row("unknown", "that x", "seed") + "\n"
        self.register(row("unknown", "that x", "seed"))
        self.assertEqual([k for _, _, k, _ in self.run_lint(patch)], ["INFERENCE-SEED"])

    def test_a_seed_row_moved_is_not_checked(self):
        patch = CSV + "@@ -1 +1 @@\n-" + row("unknown", "that x", "seed") + "\n+" + row("unknown", "that x", "seed") + "\n"
        self.register(row("unknown", "that x", "seed"))
        self.assertEqual(self.run_lint(patch), [])

    def removed(self, *added, rows=()):
        text = HEAD + "@@ -5,2 +5,%d @@\n // INFERRED: kept elsewhere\n-// INFERRED: that x\n" % (len(added) + 1)
        text += "".join("+%s\n" % l for l in added)
        for r in rows:
            text += CSV + "@@ -1 +0,0 @@\n-" + r + "\n"
        return text

    def test_a_removed_mark_with_no_address_is_flagged(self):
        self.register(row("0x00500000", "kept elsewhere", "seed"))
        flags = self.run_lint(self.removed("// the exe does it"))
        self.assertEqual([k for _, _, k, _ in flags], ["INFERRED-REMOVED"])

    def test_a_removed_mark_passes_with_an_address_added(self):
        self.register()
        self.assertEqual(self.run_lint(self.removed("// the exe does it (0x00500010)")), [])

    def test_a_removed_mark_passes_with_its_row_removed(self):
        self.register()
        self.assertEqual(self.run_lint(self.removed("// the exe does it", rows=[row("0x00500000", "that x", "seed")])), [])

    def test_a_todo_is_still_flagged_with_the_new_message(self):
        self.register()
        flags = self.run_lint(self.added("// TODO: later"))
        self.assertEqual([k for _, _, k, _ in flags], ["GUESS"])
        self.assertIn("if this describes what the exe does, reword it; if it marks something not read, keep the mark as "
                      "INFERRED: and register it", flags[0][3])


class Register(unittest.TestCase):
    def test_the_statement_follows_the_word_in_any_form(self):
        self.assertEqual(inferences.statement("/// (INFERRED, #169): the sign of it."), "the sign of it.")
        self.assertEqual(inferences.statement("// a thing is INFERRED"), "a thing is INFERRED")
        self.assertIsNone(inferences.statement("// nothing"))

    def test_normalise_and_markdown(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "i.csv")
            with open(p, "w", encoding="utf-8") as f:
                f.write("gog,file,statement,read\n<<<<<<< a\nunknown,b.rs,\"x, y\",seed\n=======\nunknown,b.rs,X,  Y,seed\n>>>>>>> b\n")
            inferences.normalise(p)
            rows = inferences.load(p)
            self.assertEqual(len(rows), 2)
            self.assertIn("| unknown |", inferences.markdown(rows))


if __name__ == "__main__":
    unittest.main()
