"""Tests of the not-needed re-read kind's ends: the plan's groups and second readers, the gather, the record's rows into
the CSV once each, and apply's change to the ledger's notes."""
import csv
import io
import json
import os
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest import mock

import nn_reread as nn


def strata(n, code="S1", label="S1 constructor doing work"):
    return [{"gog": "0x%08x" % (0x401000 + 16 * i), "name": "F%d" % i, "subsystem": "AI", "reason": "plumbing",
             "ins": 40, "stratum": label} for i in range(n)]


class Kind(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        for name, value in (("GROUPS", self.path("groups.json")), ("CSV", self.path("nn.csv"))):
            p = mock.patch.object(nn, name, value)
            p.start()
            self.addCleanup(p.stop)

    def path(self, name):
        return os.path.join(self.tmp.name, name)

    def plan(self, rows, *codes, size=30, every=20):
        with open(self.path("strata.json"), "w", encoding="utf-8") as f:
            json.dump(rows, f)
        return nn.plan(list(codes), size, every, self.path("strata.json"))

    def test_a_stratum_is_cut_in_groups_of_the_size_in_the_files_order(self):
        ids = self.plan(strata(65) + strata(3, "S5", "S5 the rest"), "S1", every=0)
        self.assertEqual(ids, ["S1-001", "S1-002", "S1-003"])
        groups = nn.load_groups()
        self.assertEqual([len(groups[g]["rows"]) for g in ids], [30, 30, 5])
        self.assertEqual(groups["S1-002"]["rows"][0]["gog"], "0x004011e0")

    def test_the_first_group_and_every_nth_after_it_get_a_second_reader(self):
        ids = self.plan(strata(30 * 25), "S1", every=20)
        self.assertEqual([i for i in ids if i.endswith(".b")], ["S1-001.b", "S1-021.b"])

    def test_the_gather_lists_the_groups_functions_with_their_reasons(self):
        self.plan(strata(2), "S1")
        text = nn.gather("S1-001.b")
        self.assertTrue(text.startswith("files:\n"))
        self.assertIn("`0x00401000` F0 (AI, 40 instructions). The ledger's reason: plumbing", text)

    def result(self, rows):
        p = self.path("result.json")
        with open(p, "w", encoding="utf-8") as f:
            json.dump({"verdict": "keep", "answer": {"verdict": "keep", "summary": "", "rows": rows}}, f)
        return p

    def rows(self):
        return list(csv.DictReader(open(nn.CSV, encoding="utf-8", newline="")))

    def test_the_record_writes_each_function_once_per_reader_and_an_unanswered_one_unsure(self):
        self.plan(strata(2), "S1")
        said = [{"gog": "0x00401000", "verdict": "present", "does": "loads a table", "where": "a.rs:3", "why": "same columns"}]
        with redirect_stdout(io.StringIO()):
            nn.record("S1-001", self.result(said))
            nn.record("S1-001", self.result(said))  # a record run again adds nothing
            nn.record("S1-001.b", self.result(said))
        got = [(r["gog"], r["verdict"], r["reader"]) for r in self.rows()]
        self.assertEqual(got, [("0x00401000", "present", "a"), ("0x00401010", "unsure", "a"),
                               ("0x00401000", "present", "b"), ("0x00401010", "unsure", "b")])
        self.assertEqual(self.rows()[0]["stratum"], "S1")

    def test_apply_drops_present_notes_scopes_scope_and_keeps_the_rest_byte_for_byte(self):
        repo = self.path("repo")
        os.makedirs(os.path.join(repo, "dev"))
        notes = os.path.join(repo, "dev", "ledger_notes.csv")
        text = ('gog,decision,note\n0x00401000,not-needed,"a table loader"\n0x00401010,not-needed,"no pad"\n'
                '0x00401020,not-needed,"frees, ""only"""\n0x00401030,replaced,"core\'s"\n')
        with open(notes, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        git = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=repo, capture_output=True)
        git("init", "-q")
        git("config", "user.name", "t")  # apply commits as the repository's own user
        git("config", "user.email", "t@example.invalid")
        git("add", "-A")
        git("commit", "-q", "-m", "base")
        with open(nn.CSV, "w", encoding="utf-8", newline="") as f:
            w = csv.DictWriter(f, nn.COLUMNS)
            w.writeheader()
            for gog, v, reader in (("0x00401000", "present", "a"), ("0x00401010", "scope", "a"), ("0x00401020", "plumbing", "a"),
                                   ("0x00401020", "present", "b")):  # a second reader's verdict changes nothing
                w.writerow({"gog": gog, "name": "F", "stratum": "S1", "verdict": v, "does": "", "where": "", "why": "",
                            "reader": reader, "session": "S1-001"})
        with mock.patch.object(nn, "NOTES", notes), mock.patch.object(nn, "REPO", repo), redirect_stdout(io.StringIO()):
            nn.apply(nn.CSV)
        self.assertEqual(open(notes, encoding="utf-8", newline="").read(),
                         'gog,decision,note\n0x00401010,not-needed,"scope: no pad"\n0x00401020,not-needed,"frees, ""only"""\n'
                         '0x00401030,replaced,"core\'s"\n')
        self.assertIn(b"1 notes of present rows removed", git("log", "-1", "--format=%s").stdout)


if __name__ == "__main__":
    unittest.main()
