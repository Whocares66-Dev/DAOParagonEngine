"""gate.sh train over a fake gate: one bad batch among seven is found by bisection, the six good ones land, the bad one is
taken off the queue, and it costs fewer builds than gating them one at a time. Run: python -m unittest discover tools/chain
"""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
FAKE = """echo x >> "$(dirname "$GATE_QUEUE")/runs"
for c in "$@"; do case $c in bad*) echo "NOT PUSHED"; exit 0 ;; esac; done
echo "$@" >> "$(dirname "$GATE_QUEUE")/pushed"
echo "PUSHED"
"""


class GateTrain(unittest.TestCase):
    def queue(self, rows, fake=FAKE):
        """Give the runner its own queue, gate, and worktree path, even inside another train."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        d = Path(tmp.name)
        (d / "queue.txt").write_text(rows, encoding="utf-8", newline="\n")
        (d / "fake.sh").write_text(fake, encoding="utf-8", newline="\n")
        return d

    def train(self, d, check=True):
        # The runner tries to fetch even with GATE_ONCE set. Give it a nonexistent worktree.
        env = dict(os.environ, GATE_QUEUE=(d / "queue.txt").as_posix(), GATE_ONCE=(d / "fake.sh").as_posix(),
                   GATE_WORKTREE=(d / "no-worktree").as_posix(), GATE_CHAIN=Path(HERE).as_posix())
        proc = subprocess.run([shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"], env=env,
                              capture_output=True, text=True, timeout=30)
        if check:
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return proc

    def test_one_bad_batch_among_seven(self):
        rows = "a c1\nb c2\nc c3\nd c4\ne bad5\nf c6\ng c7\n"
        d = self.queue(rows)
        out = self.train(d).stdout
        self.assertEqual(sorted((d / "pushed").read_text().split()), ["c1", "c2", "c3", "c4", "c6", "c7"], out)
        self.assertIn("failing batch: e", out)
        self.assertEqual((d / "queue.txt").read_text(), rows, "the queue is kept as the record")
        self.assertEqual(sorted((d / "queue.txt.done-text").read_text().splitlines()), sorted(rows.splitlines()))
        self.assertLess(len((d / "runs").read_text().split()), 7, "fewer builds than one at a time")

    def test_what_a_passing_half_leaves_is_gated_by_itself_before_anything_queued_meanwhile(self):
        d = self.queue("a c1\nb c2\nc bad3\n",
                       '[ -f "$(dirname "$GATE_QUEUE")/runs" ] || echo "d c4" >> "$GATE_QUEUE"\n'
                       'echo "$@" >> "$(dirname "$GATE_QUEUE")/tried"\n' + FAKE)
        out = self.train(d).stdout
        self.assertEqual((d / "tried").read_text().splitlines(), ["c1 c2 bad3", "c1 c2", "bad3", "c4"], out)
        self.assertIn("failing batch: c", out)

    def test_a_line_appended_after_one_was_taken_out_is_gated(self):
        # #538: c reuses b's position but is still pending.
        d = self.queue("a c1\nb c2\n")
        self.train(d)
        (d / "queue.txt").write_text("a c1\nc c3\n", newline="\n")
        out = self.train(d).stdout
        self.assertEqual((d / "pushed").read_text().split(), ["c1", "c2", "c3"], out)

    def test_only_pending_lines_run_once(self):
        cases = [
            ("a c1\nb c2\nc c3\n", 2, ["c3"]),  # migrate the old record by position
            ("a c1 \nb c2 \n", None, ["c1", "c2"]),  # the keeper appends a trailing space
        ]
        for rows, done, expected in cases:
            with self.subTest(rows=rows):
                d = self.queue(rows)
                if done is not None:
                    (d / "queue.txt.done").write_text(f"{done}\n", newline="\n")
                self.train(d)
                self.train(d)
                self.assertEqual((d / "pushed").read_text().split(), expected)
                self.assertEqual(len((d / "runs").read_text().split()), 1)

    def test_a_single_failing_batch_runs_once_and_exits(self):
        # #46: BSD wc -l pads with leading spaces on macOS, which broke the single-line check.
        d = self.queue("a bad1\n")
        out = self.train(d).stdout
        self.assertEqual(len((d / "runs").read_text().split()), 1, out)
        self.assertIn("failing batch: a", out)
        self.assertEqual((d / "queue.txt.done-text").read_text().splitlines(), ["a bad1"])

    def test_push_failure_keeps_batches_pending_for_retry(self):
        # #47: a publication failure leaves all batches pending, with no bisection.
        for rows in (["a c1"], ["a c1", "b c2"]):
            with self.subTest(rows=rows):
                d = self.queue("\n".join(rows) + "\n",
                               'echo "$@" >> "$(dirname "$GATE_QUEUE")/runs"\n'
                               'if [ -f "$(dirname "$GATE_QUEUE")/fail_push" ]; then echo "PUSH FAILED"; exit 0; fi\n'
                               'echo "$@" >> "$(dirname "$GATE_QUEUE")/pushed"\n'
                               'echo "PUSHED"\n')
                (d / "fail_push").touch()
                first = self.train(d, check=False)
                self.assertNotEqual(first.returncode, 0, first.stdout)
                self.assertIn("PUSH FAILED", first.stdout)
                self.assertNotIn("failing batch", first.stdout)
                self.assertEqual((d / "queue.txt.done-text").read_text().splitlines(), [])
                self.assertEqual(len((d / "runs").read_text().splitlines()), 1, "must not bisect on push failure")

                (d / "fail_push").unlink()
                second = self.train(d)
                expected_commits = [r.split()[1] for r in rows]
                self.assertEqual((d / "pushed").read_text().split(), expected_commits, second.stdout)
                self.assertEqual((d / "queue.txt.done-text").read_text().splitlines(), rows)


if __name__ == "__main__":
    unittest.main()
