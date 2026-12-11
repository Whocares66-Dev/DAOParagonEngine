"""gate.sh train over a fake gate: one bad batch among seven is found by bisection, the six good ones land, the bad one is
taken off the queue, and it costs fewer builds than gating them one at a time. Run: python -m unittest discover tools/chain
"""
import os
import shutil
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
FAKE = """echo x >> "$(dirname "$GATE_QUEUE")/runs"
for c in "$@"; do case $c in bad*) echo "NOT PUSHED"; exit 0 ;; esac; done
echo "$@" >> "$(dirname "$GATE_QUEUE")/pushed"
echo "PUSHED"
"""


class GateTrain(unittest.TestCase):
    def test_one_bad_batch_among_seven(self):
        with tempfile.TemporaryDirectory() as d:
            queue = os.path.join(d, "queue.txt")
            with open(queue, "w", newline="\n") as f:
                f.write("a c1\nb c2\nc c3\nd c4\ne bad5\nf c6\ng c7\n")
            fake = os.path.join(d, "fake.sh")
            with open(fake, "w", newline="\n") as f:
                f.write(FAKE)
            env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                       DAOLIB_REPO=os.path.join(d, "no-daolib"))  # no DAOLib to move: no pin bump
            out = subprocess.run([shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"], env=env, capture_output=True,
                                 text=True, timeout=30).stdout
            pushed = open(os.path.join(d, "pushed")).read().split()
            runs = len(open(os.path.join(d, "runs")).read().split())
            self.assertEqual(sorted(pushed), ["c1", "c2", "c3", "c4", "c6", "c7"], out)
            self.assertIn("failing batch: e", out)
            self.assertEqual(len(open(queue).read().splitlines()), 7, "the queue is kept as the record")
            self.assertEqual(sorted(open(queue + ".done-text").read().splitlines()), sorted(open(queue).read().splitlines()),
                             "every line gated")
            self.assertLess(runs, 7, "fewer builds than one at a time")

    def test_what_a_passing_half_leaves_is_gated_by_itself_before_anything_queued_meanwhile(self):
        with tempfile.TemporaryDirectory() as d:
            queue = os.path.join(d, "queue.txt")
            with open(queue, "w", newline="\n") as f:
                f.write("a c1\nb c2\nc bad3\n")
            fake = os.path.join(d, "fake.sh")
            with open(fake, "w", newline="\n") as f:  # a line is queued while the first train runs, and each try is noted
                f.write('[ -f "$(dirname "$GATE_QUEUE")/runs" ] || echo "d c4" >> "$GATE_QUEUE"\n'
                        'echo "$@" >> "$(dirname "$GATE_QUEUE")/tried"\n' + FAKE)
            env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                       DAOLIB_REPO=os.path.join(d, "no-daolib"))
            out = subprocess.run([shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"], env=env, capture_output=True,
                                 text=True, timeout=30).stdout
            tried = open(os.path.join(d, "tried")).read().splitlines()
            self.assertEqual(tried, ["c1 c2 bad3", "c1 c2", "bad3", "c4"], out)
            self.assertIn("failing batch: c", out)

    def test_a_line_appended_after_one_was_taken_out_is_gated(self):
        # #538: the record was by position, so a line taken out after its train and another appended reused its number
        # and was never gated. By text, the appended line is pending.
        with tempfile.TemporaryDirectory() as d:
            queue = os.path.join(d, "queue.txt")
            with open(queue, "w", newline="\n") as f:
                f.write("a c1\nb c2\n")
            fake = os.path.join(d, "fake.sh")
            with open(fake, "w", newline="\n") as f:
                f.write(FAKE)
            env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                       DAOLIB_REPO=os.path.join(d, "no-daolib"))
            train = [shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"]
            subprocess.run(train, env=env, capture_output=True, text=True, timeout=30)
            with open(queue, "w", newline="\n") as f:  # b taken out, c appended: c now stands where b stood
                f.write("a c1\nc c3\n")
            out = subprocess.run(train, env=env, capture_output=True, text=True, timeout=30).stdout
            self.assertEqual(open(os.path.join(d, "pushed")).read().split(), ["c1", "c2", "c3"], out)

    def test_the_old_record_by_position_seeds_the_new_one_once(self):
        with tempfile.TemporaryDirectory() as d:
            queue = os.path.join(d, "queue.txt")
            with open(queue, "w", newline="\n") as f:
                f.write("a c1\nb c2\nc c3\n")
            with open(queue + ".done", "w", newline="\n") as f:  # the old runner had gated the first two
                f.write("2\n")
            fake = os.path.join(d, "fake.sh")
            with open(fake, "w", newline="\n") as f:
                f.write(FAKE)
            env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                       DAOLIB_REPO=os.path.join(d, "no-daolib"))
            out = subprocess.run([shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"], env=env, capture_output=True,
                                 text=True, timeout=30).stdout
            self.assertEqual(open(os.path.join(d, "pushed")).read().split(), ["c3"], out)

    def test_a_line_with_a_trailing_space_is_gated_once(self):
        # The keeper's lines end with a space (the commits joined by tr); train_pick.py gives them back without it, so a
        # record compared whole never matched and the train ran the batch again and again.
        with tempfile.TemporaryDirectory() as d:
            queue = os.path.join(d, "queue.txt")
            with open(queue, "w", newline="\n") as f:
                f.write("a c1 \nb c2 \n")
            fake = os.path.join(d, "fake.sh")
            with open(fake, "w", newline="\n") as f:
                f.write(FAKE)
            env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                       DAOLIB_REPO=os.path.join(d, "no-daolib"))
            out = subprocess.run([shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"], env=env, capture_output=True,
                                 text=True, timeout=30).stdout
            self.assertEqual(len(open(os.path.join(d, "runs")).read().split()), 1, out)

    def test_a_single_failing_batch_runs_once_and_exits(self):
        # Regression for #46: BSD wc -l pads with leading spaces on macOS, which broke `[ "$k" = 1 ]`.
        with tempfile.TemporaryDirectory() as d:
            queue = os.path.join(d, "queue.txt")
            with open(queue, "w", newline="\n") as f:
                f.write("a bad1\n")
            fake = os.path.join(d, "fake.sh")
            with open(fake, "w", newline="\n") as f:
                f.write(FAKE)
            env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                       DAOLIB_REPO=os.path.join(d, "no-daolib"))
            proc = subprocess.run([shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"], env=env,
                                  capture_output=True, text=True, timeout=30)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertEqual(len(open(os.path.join(d, "runs")).read().split()), 1, proc.stdout)
            self.assertIn("failing batch: a", proc.stdout)
            self.assertEqual(open(queue + ".done-text").read().splitlines(), ["a bad1"])

    def test_push_failure_keeps_batches_pending_for_retry(self):
        # Regression for #47: PUSH FAILED is a publication failure, not a failing batch; do not mark done or bisect.
        for rows in (["a c1"], ["a c1", "b c2"]):
            with self.subTest(rows=rows), tempfile.TemporaryDirectory() as d:
                queue = os.path.join(d, "queue.txt")
                with open(queue, "w", newline="\n") as f:
                    f.write("\n".join(rows) + "\n")
                fail_flag = os.path.join(d, "fail_push")
                with open(fail_flag, "w") as f:
                    f.write("1")
                fake = os.path.join(d, "fake.sh")
                with open(fake, "w", newline="\n") as f:
                    f.write(
                        'echo "$@" >> "$(dirname "$GATE_QUEUE")/runs"\n'
                        'if [ -f "$(dirname "$GATE_QUEUE")/fail_push" ]; then echo "PUSH FAILED"; exit 0; fi\n'
                        'echo "$@" >> "$(dirname "$GATE_QUEUE")/pushed"\n'
                        'echo "PUSHED"\n'
                    )
                env = dict(os.environ, GATE_QUEUE=queue.replace("\\", "/"), GATE_ONCE=fake.replace("\\", "/"),
                           DAOLIB_REPO=os.path.join(d, "no-daolib"))
                cmd = [shutil.which("bash"), os.path.join(HERE, "gate.sh"), "train"]

                first = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=30)
                self.assertNotEqual(first.returncode, 0, first.stdout)
                self.assertIn("PUSH FAILED", first.stdout)
                self.assertNotIn("failing batch", first.stdout)
                self.assertEqual(open(queue + ".done-text").read().splitlines(), [], "unlanded batch must stay pending")
                self.assertEqual(len(open(os.path.join(d, "runs")).read().splitlines()), 1, "must not bisect on push failure")

                os.remove(fail_flag)
                second = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=30)
                self.assertEqual(second.returncode, 0, second.stdout + second.stderr)
                expected_commits = [r.split()[1] for r in rows]
                self.assertEqual(open(os.path.join(d, "pushed")).read().split(), expected_commits, second.stdout)
                self.assertEqual(open(queue + ".done-text").read().splitlines(), rows)


if __name__ == "__main__":
    unittest.main()
