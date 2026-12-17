"""Tests of drive.py's own rules: the queue, batching by files, the stages' verdicts, the record's call, a stopped run
going on, the check's findings to their items, and the train's outcome read back."""
import argparse
import io
import json
import os
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import drive
import port


class Records(unittest.TestCase):
    """A queue and records of their own, in a temporary folder."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        for name, value in (("QUEUE", os.path.join(self.tmp.name, "work_queue.jsonl")), ("RECORDS", os.path.join(self.tmp.name, "drive")),
                            ("RUNNER_LOG", os.path.join(self.tmp.name, "gate_runner.log"))):
            p = mock.patch.object(drive, name, value)
            p.start()
            self.addCleanup(p.stop)
        self.addCleanup(self.tmp.cleanup)
        cheap = mock.patch.object(drive, "cheap", return_value=(0, "ALL PASS"))
        self.cheap = cheap.start()
        self.addCleanup(cheap.stop)

    def add(self, *payloads, kind="issue"):
        with redirect_stdout(io.StringIO()) as out:
            drive.cmd_add(argparse.Namespace(kind=kind, payload=list(payloads)))
        return out.getvalue()

    def gathered(self, payload, files=()):
        i = drive.item_id("issue", payload)
        os.makedirs(drive.folder(i))
        with open(os.path.join(drive.folder(i), "input.md"), "w", encoding="utf-8") as f:
            f.write("# Issue #%s: the camera turns the wrong way" % payload)
        drive.save(i, {"state": "gathered", "kind": "issue", "payload": payload, "files": list(files)})
        return {"id": i}


def answer(verdict, summary="the cause, from the code", question="", commit=""):
    return {"verdict": verdict, "summary": summary, "question": question, "commit": commit}


class Queue(Records):
    def test_items_are_appended_once_each_with_their_kind(self):
        self.add("497", "501")
        out = self.add("497", "504")
        self.assertIn("issue-497: already queued", out)
        self.assertEqual([(i["id"], i["kind"], i["payload"]) for i in drive.items()],
                         [("issue-497", "issue", "497"), ("issue-501", "issue", "501"), ("issue-504", "issue", "504")])

    def test_an_unknown_kind_is_refused_when_added(self):
        with self.assertRaises(SystemExit):
            self.add("1", kind="nosuch")
        self.assertEqual(drive.items(), [])

    def test_the_list_shows_each_items_state_from_its_record(self):
        self.add("497", "501")
        drive.save("issue-501", {"state": "recorded", "verdict": "user", "question": "Keep vanilla's bug?"})
        with redirect_stdout(io.StringIO()) as out:
            drive.cmd_list(None)
        rows = out.getvalue().splitlines()
        self.assertRegex(rows[0], r"^issue-497\s+queued")
        self.assertRegex(rows[1], r"^issue-501\s+recorded\s+user\s+Keep vanilla's bug\?")


class Kinds(unittest.TestCase):
    def test_the_issue_kind_is_its_skills_driver_block_and_stages(self):
        k = drive.kind("issue")
        self.assertEqual((k["agents"], k["model"], k["effort"], k["batch"]), ("single", "opus", "high", 4))
        self.assertEqual([n for n, _ in k["stages"]], ["investigate", "fix"])
        self.assertIn("{payload}", k["gather"])

    def test_a_kind_the_driver_cannot_run_is_refused(self):
        skill = "---\nname: x-pipeline\ndriver:\n  agents: pair_judge\n---\n## Stage: port\ntext\n"
        with mock.patch.dict(drive.SKILLS, {"x-pipeline": skill}), self.assertRaises(SystemExit):
            drive.kind("x")


class Mcp(unittest.TestCase):
    def test_only_requested_servers_are_configured_once(self):
        cases = [(["ghilana"], "ghilana"), (["ghidra-dao/get_code", "ghidra-dao/xrefs"], "ghidra-dao")]
        project = json.loads((Path(drive.REPO) / ".mcp.json").read_text(encoding="utf-8"))["mcpServers"]
        for entries, server in cases:
            with self.subTest(entries=entries), tempfile.TemporaryDirectory() as d:
                path = drive.port.mcp_config(entries, os.path.join(d, "x.mcp.json"))
                configured = json.loads(Path(path).read_text(encoding="utf-8"))["mcpServers"]
                self.assertEqual(list(configured), [server])
                # Do not dump project server settings into a failed test log.
                self.assertTrue(configured[server] == project[server], "preserve the project's server settings")

    def test_the_issue_kind_reads_the_game_through_ghilana_and_the_exe_through_ghidras_read_tools_alone(self):
        allowed = drive.port.mcp_allowed(drive.kind("issue")["mcp"])
        self.assertIn("mcp__ghilana", allowed)
        self.assertIn("mcp__ghidra-dao__get_code", allowed)
        self.assertFalse([a for a in allowed if a.startswith("mcp__ghidra-dao") and ("rename" in a or "patch" in a or a == "mcp__ghidra-dao")])


class OneCommit(unittest.TestCase):
    def test_a_run_reads_a_kinds_skill_once_whatever_the_checkout_does_after(self):
        """Code and settings from one commit for a run's life: a skill changed under a running run is not read."""
        first = drive.skill_text("issue-pipeline")
        with mock.patch.dict(drive.SKILLS, {}, clear=True), mock.patch.object(drive, "skill_text") as read:
            read.return_value = first
            self.assertEqual(drive.kind("issue")["model"], "opus")
            read.return_value = first.replace("model: opus", "model: haiku")
            self.assertEqual(drive.kind("issue")["model"], "opus")
            drive.kind("issue")
            self.assertEqual(read.call_count, 1)


class Bash(unittest.TestCase):
    def test_gate_commands_use_an_absolute_bash_path_outside_windows_system32(self):
        for run, mode in ((drive.cheap, "cheap"), (drive.check, "check")):
            with self.subTest(mode=mode), mock.patch.object(drive, "sh") as sh:
                run("wt", {"CARGO_TARGET_DIR": "target"})
                bash, script, *args = sh.call_args.args
                self.assertTrue(os.path.isabs(bash))
                self.assertIn(os.path.basename(bash).lower(), ("bash", "bash.exe"))
                self.assertNotIn("system32", bash.lower())
                self.assertEqual([script, *args], ["wt/tools/chain/gate.sh", mode, "wt", "target"])


class Batching(Records):
    def test_items_naming_a_file_in_common_go_together_cut_at_the_batch_size(self):
        todo = [("a", ["x.rs"]), ("b", []), ("c", ["y.rs"]), ("d", ["x.rs", "y.rs"]), ("e", [])]
        self.assertEqual(drive.batches(todo, 2), [["a", "c"], ["d"], ["b", "e"]])

    @staticmethod
    def pieces(paths):
        files = dict(zip("abcd", paths))
        return [{"kind": "issue", "items": [name]} for name in files], lambda b: {files[i] for i in b["items"]}

    def test_free_pieces_fill_a_batch_in_order_up_to_the_size_limit(self):
        # A shared file holds only its own piece back, even when several pieces fit one batch.
        cases = [
            (["x.rs", "y.rs"], set(), 4, ["a", "b"], []),
            (["tree.rs", "anim.rs", "world.rs", "vfx.rs"], {"tree.rs", "world.rs"}, 4, ["b", "d"], [["a"], ["c"]]),
            (["x.rs", "y.rs", "z.rs"], set(), 2, ["a", "b"], [["c"]]),
        ]
        for paths, working, size, selected, remaining in cases:
            with self.subTest(paths=paths, working=working, size=size):
                waiting, files = self.pieces(paths)
                self.assertEqual(drive.take(waiting, working, files, size)["items"], selected)
                self.assertEqual([w["items"] for w in waiting], remaining)

    @mock.patch.object(port, "FINDINGS", 800)
    def test_a_long_report_keeps_its_head_and_its_tail(self):
        report = "FAIL lint\n" + "x" * 1_600 + "\ntest a::b ... FAILED"
        cut = drive.findings(report)
        self.assertTrue(cut.startswith("FAIL lint"))
        self.assertTrue(cut.endswith("test a::b ... FAILED"))
        self.assertLess(len(cut), 1_000)
        self.assertEqual(drive.findings("FAIL lint"), "FAIL lint")

    def test_batches_of_items_naming_no_file_do_not_wait_on_each_other(self):
        for i in ("issue-1", "issue-2"):
            drive.save(i, {"state": "gathered", "files": []})
        drive.save("issue-3", {"state": "gathered", "files": ["x.rs"]})
        one, two = drive.batch_files({"items": ["issue-1"]}), drive.batch_files({"items": ["issue-2", "issue-3"]})
        self.assertFalse(one & two)
        self.assertIn("x.rs", two)

    def test_a_batch_waits_while_a_running_batch_has_one_of_its_files(self):
        waiting, files = self.pieces(["x.rs", "y.rs"])
        self.assertEqual(drive.take(waiting, {"x.rs"}, files)["items"], ["b"])
        self.assertEqual([w["items"] for w in waiting], [["a"]])
        self.assertIsNone(drive.take(waiting, {"x.rs"}, files))


class Verdicts(Records):
    def work(self, answers, made="abc123", issue="497"):
        """The item through its stages with these answers; (its record, the prompts, the patched calls)."""
        prompts, sessions = [], []

        def ask(prompt, wt, env, model, log, session=None, schema=None, effort=None, tools=None, turns=80, mcp=None):
            prompts.append(prompt)
            sessions.append(session)
            return answers.pop(0), 0.5, 3, 1.0, "s1"

        it = self.gathered(issue)
        with mock.patch.object(drive, "ask", ask), mock.patch.object(drive, "discard") as discard, \
                mock.patch.object(drive, "commit_item", return_value=made) as commit, \
                mock.patch.object(drive, "files_of", return_value=["crates/paragon/src/input/camera.rs"]), \
                mock.patch.object(drive, "record") as record:
            rec = drive.work(it, drive.kind("issue"), "wt", {})
        return rec, prompts, sessions, discard, commit, record

    def test_terminal_verdicts_discard_edits_and_record_the_reason_or_question(self):
        cases = [
            ("close", "fixed by 639a7e06", ""),
            ("keep", "a vanilla bug kept for parity", ""),
            ("user", "the original hits twice", "Keep vanilla's double hit?"),
        ]
        for issue, (verdict, summary, question) in enumerate(cases, 497):
            with self.subTest(verdict=verdict):
                rec, prompts, _, discard, commit, record = self.work(
                    [answer(verdict, summary, question)], issue=str(issue))
                self.assertEqual((rec["state"], rec["verdict"]), ("verdict", verdict))
                self.assertEqual((rec["summary"], rec["question"]), (summary, question))
                discard.assert_called_once()
                commit.assert_not_called()
                record.assert_called_once()
                self.assertEqual(len(prompts), 1)

    def test_a_cut_short_stage_finishes_once_in_the_same_session_its_edits_kept(self):
        cut = {"verdict": "", "summary": "no answer (exit 1)", "question": "", "commit": ""}
        rec, prompts, sessions, discard, commit, _ = self.work([cut, answer("fixed", commit="The fix")])
        self.assertEqual(rec["state"], "written")
        self.assertIn("Your edits are in the worktree", prompts[1])
        self.assertEqual(sessions[1], "s1")
        discard.assert_not_called()

    def test_a_stage_cut_short_twice_fails_and_is_discarded(self):
        cut = {"verdict": "", "summary": "no answer (exit 1)", "question": "", "commit": ""}
        rec, prompts, _, discard, _, _ = self.work([cut, dict(cut)])
        self.assertEqual((rec["state"], len(prompts)), ("failed", 2))
        discard.assert_called_once()

    def test_an_agents_subject_a_little_over_120_is_kept_not_replaced_by_the_summary(self):
        short = "Chunk viewer registration ledgered as covered by ChunkOrigin::copy_focus; SetViewer's jump never fires"
        for line in (short, short + " when the viewer is already active"):
            with self.subTest(line=line):
                subject = drive.subject({"commit": line, "summary": "Cause: the ledger row said so."},
                                        {"payload": "466"}, drive.kind("issue"))
                self.assertEqual(subject, line + " (#466)")

    def test_the_writers_end_sends_its_whole_report_back_before_the_commit(self):
        self.cheap.side_effect = [(1, "FAIL lint (1 s)\ncrates/x.rs:3 GUESS"), (0, "ALL PASS")]
        rec, prompts, sessions, _, commit, _ = self.work(
            [answer("fixed", "the cause", commit="The first try"), answer("fixed", "the cause, the lint's word gone", commit="The cause read from the exe")])
        self.assertEqual(rec["state"], "written")
        self.assertIn("Fix every finding", prompts[1])
        self.assertIn("FAIL lint (1 s)", prompts[1])
        self.assertIn("crates/x.rs:3 GUESS", prompts[1])
        self.assertEqual(sessions[1], "s1")
        self.assertEqual(self.cheap.call_count, 2)
        self.assertTrue(commit.call_args[0][2].startswith("The cause read from the exe (#497)"))

    def test_the_writers_end_runs_three_times_at_most(self):
        self.cheap.return_value = (1, "FAIL workspace clippy: does not compile (2 s)")
        rec, prompts, _, _, commit, _ = self.work([answer("fixed", commit="The fix")] * 3)
        self.assertEqual((self.cheap.call_count, len(prompts)), (3, 3))
        commit.assert_called_once()  # the batch's check takes it from there

    def test_next_goes_on_in_the_same_session_and_fixed_commits_with_the_items_reference(self):
        rec, prompts, sessions, _, commit, record = self.work(
            [answer("next"), answer("fixed", "the yaw's sign, from the exe", commit="The camera turns by the exe's yaw sign")])
        self.assertEqual((rec["state"], rec["verdict"]), ("written", "fixed"))
        self.assertEqual(rec["subject"], "The camera turns by the exe's yaw sign (#497)")
        self.assertTrue(commit.call_args[0][2].startswith("The camera turns by the exe's yaw sign (#497)\n\nthe yaw's sign"))
        self.assertEqual(rec["files"], ["crates/paragon/src/input/camera.rs"])
        self.assertEqual(sessions, [None, "s1"])
        self.assertTrue(prompts[0].startswith("# The principles"))
        self.assertIn("Only the keeper changes what counts as an error", prompts[0])
        self.assertNotIn("# The driver", prompts[0])
        self.assertIn("# Issue #497", prompts[0])
        self.assertNotIn("# The principles", prompts[1])
        self.assertIn("next stage on the same item: fix", prompts[1])
        record.assert_not_called()  # a fixed item is recorded once the train has pushed it

    def test_fixed_with_no_change_fails(self):
        rec, *_ = self.work([answer("next"), answer("fixed", commit="The camera turns by the exe's yaw sign")], made=None)
        self.assertEqual((rec["state"], rec["why"]), ("failed", "answered fixed with no change"))

    def test_next_at_the_last_stage_fails(self):
        rec, *_ = self.work([answer("next"), answer("next")])
        self.assertEqual(rec["state"], "failed")


class Resume(Records):
    def test_a_stopped_stage_is_asked_again_in_its_session(self):
        it = self.gathered("497")
        k = drive.kind("issue")
        cut = {"verdict": "cannot", "summary": "no answer (exit 1)"}
        prompts = []

        def ask(answer_):
            def f(prompt, wt, env, model, log, session=None, schema=None, effort=None, tools=None, turns=80, mcp=None):
                prompts.append((prompt, session))
                return answer_, 0.2, 1, 0.5, "s1"
            return f

        with mock.patch.object(port, "STOP", ["a usage limit was hit"]), mock.patch.object(drive, "ask", ask(cut)):
            rec = drive.work(it, k, "wt", {})
        self.assertEqual((rec["state"], rec["stage"], rec["asking"], rec["session"]), ("working", 0, True, "s1"))
        with mock.patch.object(port, "STOP", []), mock.patch.object(drive, "ask", ask(answer("close", "superseded by #505"))), \
                mock.patch.object(drive, "discard"), mock.patch.object(drive, "record"):
            rec = drive.work(it, k, "wt", {})
        self.assertEqual(rec["state"], "verdict")
        again, session = prompts[1]
        self.assertIn("do this stage again", again)
        self.assertNotIn("# The principles", again)
        self.assertEqual(session, "s1")


class TwoPhases(Records):
    """The first phase investigates every item; the fixes are batched by the files the investigations named."""

    def investigate(self, answers):
        """Each item's first stage through investigate(), with the agent's answer by item: {id: answer}."""
        self.requests = []

        def ask(prompt, wt, env, model, log, session=None, schema=None, effort=None, tools=None, turns=80, mcp=None):
            self.requests.append((tools, schema, prompt))
            return answers[os.path.basename(os.path.dirname(log))], 0.5, 3, 1.0, "s-" + os.path.basename(os.path.dirname(log))

        with mock.patch.object(drive, "ask", ask), mock.patch.object(drive, "reader", return_value="wt"), \
                mock.patch.object(drive, "discard") as discard, mock.patch.object(drive, "record") as record:
            broke = drive.investigate(list(answers), drive.kind("issue"))
        self.assertEqual(broke, [])
        discard.assert_not_called()  # the shared checkout: nothing in it changed, and nothing puts it back
        return record

    def test_two_items_whose_investigations_name_a_common_file_are_fixed_in_one_batch(self):
        self.gathered("138", files=["crates/paragon/src/audio/creature_sound.rs"])
        self.gathered("371", files=["crates/core/src/creature_update.rs"])
        both = ["crates/core/src/audio/emitters.rs", "crates/paragon/src/audio/creature_sound.rs"]
        self.investigate({"issue-138": dict(answer("next"), files=both), "issue-371": dict(answer("next"), files=both[:1])})
        recs = {i: drive.load(i) for i in ("issue-138", "issue-371")}
        self.assertEqual([r["state"] for r in recs.values()], ["investigated", "investigated"])
        self.assertEqual(recs["issue-371"]["files"], ["crates/core/src/audio/emitters.rs"])
        self.assertEqual(drive.batches([(i, r["files"]) for i, r in recs.items()], 4), [["issue-138", "issue-371"]])

    def test_an_investigation_that_names_no_file_stands_alone(self):
        self.gathered("226", files=["crates/paragon/src/world/level.rs"])
        self.investigate({"issue-226": answer("next")})
        self.assertEqual(drive.load("issue-226")["files"], [])
        waiting = [{"kind": "issue", "items": ["issue-226"]}]
        taken = drive.take(waiting, {"crates/paragon/src/world/level.rs"}, drive.batch_files)
        self.assertEqual(taken["items"], ["issue-226"])
        # Its own work stays reserved until this slot finishes.
        self.assertIsNone(drive.take([taken], drive.batch_files(taken), drive.batch_files))

    def test_a_read_only_investigation_can_close_and_record_without_a_fix_batch(self):
        self.gathered("402")
        record = self.investigate({"issue-402": answer("close", "fixed by 6e2d42e0")})
        (tools, schema, prompt), = self.requests
        self.assertNotIn("Edit", tools)
        self.assertNotIn("Write", tools)
        self.assertIn("Read", tools)
        self.assertEqual(set(json.loads(schema)["required"]), {"verdict", "summary", "question", "commit", "files"})
        self.assertIn("Answer with `verdict`", prompt)
        self.assertIn("`files`", prompt)
        rec = drive.load("issue-402")
        self.assertEqual((rec["state"], rec["verdict"]), ("verdict", "close"))
        record.assert_called_once()

    def test_after_the_first_phase_the_fix_resumes_the_investigations_session(self):
        self.gathered("497")
        self.investigate({"issue-497": dict(answer("next"), files=["crates/paragon/src/input/camera.rs"])})
        self.assertEqual(drive.load("issue-497")["state"], "investigated")
        prompts, sessions = [], []

        def ask(prompt, wt, env, model, log, session=None, schema=None, effort=None, tools=None, turns=80, mcp=None):
            prompts.append(prompt)
            sessions.append(session)
            return answer("fixed", "the yaw's sign", commit="The camera turns by the exe's yaw sign"), 0.5, 3, 1.0, session

        with mock.patch.object(drive, "ask", ask), mock.patch.object(drive, "commit_item", return_value="abc"), \
                mock.patch.object(drive, "files_of", return_value=["crates/paragon/src/input/camera.rs"]):
            rec = drive.work({"id": "issue-497"}, drive.kind("issue"), "wt", {})
        self.assertEqual((rec["state"], sessions), ("written", ["s-issue-497"]))
        self.assertIn("next stage on the same item: fix", prompts[0])


class Record(Records):
    def test_the_kinds_record_command_gets_the_payload_and_the_result(self):
        drive.save("issue-497", {"state": "landed", "kind": "issue", "payload": "497", "verdict": "fixed", "summary": "the sign",
                                 "landed": "f00d", "checks": ["PASS fmt"]})
        calls = []
        with mock.patch.object(drive, "sh", lambda *cmd, cwd=None, **kw: calls.append((cmd, cwd)) or (0, "https://github.com/x/1#c")):
            rec = drive.record("issue-497", drive.load("issue-497"), drive.kind("issue"))
        result = os.path.join(drive.folder("issue-497"), "result.json")
        self.assertEqual(calls, [(("python", "tools/chain/kinds/issue.py", "record", "497", result), drive.REPO)])
        self.assertEqual(json.loads(Path(result).read_text(encoding="utf-8")),
                         {"verdict": "fixed", "summary": "the sign", "question": "", "commit": "f00d", "checks": ["PASS fmt"],
                          "answer": {}})
        self.assertEqual(rec["state"], "recorded")

    def test_a_record_that_fails_is_kept_to_try_again(self):
        drive.save("issue-497", {"state": "verdict", "kind": "issue", "payload": "497", "verdict": "close", "summary": "gone"})
        with mock.patch.object(drive, "sh", return_value=(1, "the PII guard refused the comment")):
            rec = drive.record("issue-497", drive.load("issue-497"), drive.kind("issue"))
        self.assertEqual(rec["state"], "verdict")
        self.assertIn("PII guard", drive.load("issue-497")["record_error"])


class ReadOnlyKind(Records):
    """A kind that only reads (the not-needed re-read): its own answer schema, its rows to its record, no slot or train."""

    def test_its_item_is_read_once_and_its_rows_reach_the_record(self):
        i = drive.item_id("nn-reread", "S1-001")
        os.makedirs(drive.folder(i))
        with open(os.path.join(drive.folder(i), "input.md"), "w", encoding="utf-8") as f:
            f.write("# Group S1-001")
        drive.save(i, {"state": "gathered", "kind": "nn-reread", "payload": "S1-001", "files": []})
        seen = {}
        rows = [{"gog": "0x00a3bbb0", "verdict": "present", "does": "loads the state table", "where": "x.rs:1", "why": "same"}]

        def ask(prompt, wt, env, model, log, session=None, schema=None, effort=None, tools=None, turns=80, mcp=None):
            seen.update(prompt=prompt, schema=schema, tools=tools, wt=wt)
            return {"verdict": "keep", "summary": "1 present", "rows": rows}, 0.4, 20, 3.0, "s1"

        calls = []
        with mock.patch.object(drive, "ask", ask), mock.patch.object(drive, "reader", return_value="drive-read"), \
                mock.patch.object(drive, "discard") as discard, \
                mock.patch.object(drive, "sh", lambda *cmd, cwd=None, **kw: calls.append(cmd) or (0, "S1-001: 1 verdicts")):
            broke = drive.investigate([i], drive.kind("nn-reread"), width=3)
        self.assertEqual(broke, [])
        discard.assert_not_called()
        self.assertEqual(seen["wt"], "drive-read")
        self.assertIn("rows", json.loads(seen["schema"])["properties"])
        self.assertNotIn("Edit", seen["tools"])
        self.assertIn("Bash(python tools/chain/kinds/nn_reread.py fn:*)", seen["tools"])
        self.assertIn("`rows`", seen["prompt"])
        self.assertEqual(drive.load(i)["state"], "recorded")
        result = os.path.join(drive.folder(i), "result.json")
        self.assertEqual(calls, [("python", "tools/chain/kinds/nn_reread.py", "record", "S1-001", result)])
        self.assertEqual(json.loads(Path(result).read_text(encoding="utf-8"))["answer"]["rows"], rows)

    def test_a_run_of_it_takes_no_slot(self):
        self.add("S1-001", kind="nn-reread")
        ran = []
        with mock.patch.object(drive, "fetch"), mock.patch.object(port, "base"), \
                mock.patch.object(drive, "gather", lambda it, k: drive.save(it["id"], {"state": "gathered", "kind": it["kind"],
                                                                                        "payload": it["payload"], "files": []})
                                  or drive.load(it["id"])), \
                mock.patch.object(drive, "investigate", lambda ids, k, width=8: ran.append((ids, width)) or []), \
                mock.patch.object(drive, "run_batch") as run_batch, redirect_stdout(io.StringIO()):
            drive.cmd_run(argparse.Namespace(slots=6, wait=0))
        self.assertEqual(ran, [(["nn-reread-S1-001"], 6)])
        run_batch.assert_not_called()


class Findings(unittest.TestCase):
    def test_findings_go_to_named_owners_or_everyone_if_none_are_named(self):
        recs = {"a": {"files": ["crates/core/src/x.rs"]}, "b": {"files": ["crates/core/src/y.rs"]}}
        for report, owners in (("error[E0308]\n  --> crates\\core\\src\\y.rs:4:9", ["b"]), ("FAIL PII guard", ["a", "b"])):
            with self.subTest(report=report):
                self.assertEqual(drive.owners(report, recs), owners)


class Fold(unittest.TestCase):
    """fix-pass changes folded into the commit of the item that owns them, in a real repository."""

    def test_a_fix_lands_in_its_items_commit_and_the_batch_keeps_one_commit_per_item(self):
        with tempfile.TemporaryDirectory() as wt:
            git = lambda *a: port.sh("git", *a, cwd=wt)
            git("init", "-q")
            git("config", "user.email", "t@example.invalid")
            git("config", "user.name", "t")
            for name, text in (("base.txt", "0\n"), ("a.rs", "a\n"), ("b.rs", "b\n")):
                with open(os.path.join(wt, name), "w") as f:
                    f.write(text)
                git("add", name)
                git("commit", "-q", "-m", "the base" if name == "base.txt" else "item " + name[0])
                if name == "base.txt":
                    git("update-ref", "refs/remotes/origin/master", "HEAD")
            with open(os.path.join(wt, "a.rs"), "a") as f:
                f.write("fixed\n")
            recs = {"a": {"subject": "item a", "files": ["a.rs"]}, "b": {"subject": "item b", "files": ["b.rs"]}}
            drive.fold(wt, dict(os.environ), recs)
            self.assertEqual([s for _, s in drive.ours(wt)], ["item a", "item b"])
            self.assertEqual(git("show", "HEAD~1:a.rs")[1], "a\nfixed\n")
            self.assertEqual(drive.changed(wt), [])


class Landings(Records):
    def gated(self, payload, subject, batch, commits):
        drive.save(drive.item_id("issue", payload), {"state": "gated", "kind": "issue", "payload": payload, "verdict": "fixed",
                                                     "subject": subject, "batch": batch, "commits": commits})

    def test_a_pushed_item_is_recorded_and_a_failed_batchs_item_fails(self):
        self.add("497", "501", "504")
        self.gated("497", "The yaw's sign (#497)", "issue-1114-0300-1", ["aaaaaaaa11"])
        self.gated("501", "The pause clip (#501)", "issue-1114-0300-2", ["bbbbbbbb22"])
        self.gated("504", "The step length (#504)", "issue-1114-0300-3", ["cccccccc33"])
        with open(drive.RUNNER_LOG, "w", encoding="utf-8") as f:
            f.write("train [issue-1114-0300-2 ]: NOT PUSHED (x.log)\n  failing batch: issue-1114-0300-2 (taken off the queue)\n")
        master = "f00d\tThe yaw's sign (#497)\nbeef\tAn older change\n"
        recorded = []
        with mock.patch.object(drive, "fetch"), mock.patch.object(drive, "sh", return_value=(0, master)), \
                mock.patch.object(drive, "record", lambda i, rec, k: recorded.append((i, rec["landed"]))):
            left = drive.landings()
        self.assertEqual(recorded, [("issue-497", "f00d")])
        self.assertEqual(drive.load("issue-501")["state"], "failed")
        self.assertEqual((drive.load("issue-504")["state"], left), ("gated", 1))

    def test_a_skipped_commit_fails_its_item(self):
        rec = {"batch": "issue-1", "commits": ["cccccccc33"]}
        self.assertTrue(drive.failed_at_train(rec, "train [issue-1 ]: PUSHED SKIPPED cccccccc33 (x.log)"))
        self.assertFalse(drive.failed_at_train(rec, "train [issue-10 ]: NOT PUSHED\n  failing batch: issue-10 (taken off the queue)"))


if __name__ == "__main__":
    unittest.main()
