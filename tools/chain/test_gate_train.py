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
                                 text=True).stdout
            pushed = open(os.path.join(d, "pushed")).read().split()
            runs = len(open(os.path.join(d, "runs")).read().split())
            self.assertEqual(sorted(pushed), ["c1", "c2", "c3", "c4", "c6", "c7"], out)
            self.assertIn("failing batch: e", out)
            self.assertEqual(len(open(queue).read().splitlines()), 7, "the queue is kept as the record")
            self.assertEqual(open(queue + ".done").read().strip(), "7", "every line gated")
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
                                 text=True).stdout
            tried = open(os.path.join(d, "tried")).read().splitlines()
            self.assertEqual(tried, ["c1 c2 bad3", "c1 c2", "bad3", "c4"], out)
            self.assertIn("failing batch: c", out)


if __name__ == "__main__":
    unittest.main()
