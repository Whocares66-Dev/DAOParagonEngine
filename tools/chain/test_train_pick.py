"""train_pick.py: the lane and the blame (no git: files are given). Run: python -m unittest discover tools/chain"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import train_pick  # noqa: E402

FILES = {"c1": ["crates/core/src/world.rs"], "c2": ["tools/chain/pipeline.py"], "c3": ["crates/paragon/src/ui/hud.rs"],
         "c4": ["native/daolib.rev"]}
files = FILES.get


class Lane(unittest.TestCase):
    def test_only_the_highest_priority_lane_runs_in_queue_order(self):
        cases = [
            ([("port-a", "c1"), ("tool-fix", "c2"), ("port-b", "c3")], [2]),
            ([("tool-a", "c2"), ("port-a", "c1"), ("tool-b", "c2")], [1, 3]),
            ([("tool-a", "c2"), ("urgent-pin", "c4")], [2]),
            ([("port-a", "c1"), ("urgent-pin", "c4")], [2]),
            ([("tool-a", "c2"), ("rules-lint", "c2"), ("port-a", "c1"), ("rules-gate", "c2")], [2, 4]),
            ([("port-a", "c1"), ("port-b", "c3")], [1, 2]),
        ]
        for queue, selected in cases:
            with self.subTest(queue=queue):
                rows = [[str(i), name, commit] for i, (name, commit) in enumerate(queue, 1)]
                expected = [rows[i - 1].copy() for i in selected]
                self.assertEqual(train_pick.lane(rows, files), expected)


class Blame(unittest.TestCase):
    rows = [["1", "port-a", "c1"], ["2", "port-b", "c3"]]

    def test_only_files_named_in_the_failure_count(self):
        cases = [
            ("error[E0061]: ...\n --> crates\\paragon\\src\\ui\\hud.rs:12:5\n", [self.rows[1]]),
            ("SKIPPED c9 (conflict: crates/core/src/world.rs )\nPASS fmt\nFAIL workspace clippy and tests\n"
             "thread 't' panicked at crates\\paragon\\src\\ui\\hud.rs:6937:13:\n", [self.rows[1]]),
            ("crates/core/src/world.rs:1\ncrates/paragon/src/ui/hud.rs:2\n", self.rows),
            ("FAIL tools tests\n", []),
        ]
        for log, expected in cases:
            with self.subTest(log=log):
                rows = [row.copy() for row in self.rows]
                self.assertEqual(train_pick.blame(log, rows, files), expected)

    def test_a_failing_test_is_put_on_the_batch_that_added_it_whoever_else_changed_its_file(self):
        rows = self.rows + [["3", "port-c", "c5"]]
        shared = dict(FILES, c5=["crates/paragon/src/ui/hud.rs"]).get  # c3 and c5 both change hud.rs
        added = {"c1": {"world_keeps_its_rule"}, "c3": {"hud_shows_the_bar"}, "c5": {"hud_hides_the_bar"}}
        log = ("FAIL workspace clippy and tests\ntest ui::hud::tests::hud_hides_the_bar ... FAILED\n"
               "test world::tests::world_keeps_its_rule ... FAILED\n"
               "thread 'ui::hud::tests::hud_hides_the_bar' (1) panicked at crates\\paragon\\src\\ui\\hud.rs:9:5:\n")
        self.assertEqual(train_pick.blame(log, rows, shared, lambda c: added[c]), [rows[0], rows[2]])
        # A failing test no batch of the train added was there before: the files decide, and here two share the file.
        old = "FAIL workspace clippy and tests\ntest ui::hud::tests::there_before ... FAILED\npanicked at crates\\paragon\\src\\ui\\hud.rs:9:5:\n"
        self.assertEqual(train_pick.blame(old, rows, shared, lambda c: added[c]), [])

    def test_a_shared_file_prevents_blame_even_if_another_file_has_one_owner(self):
        rows = self.rows + [["3", "port-c", "c5"]]  # c5 changes hud.rs too: which of the two broke it is not known
        shared = dict(FILES, c5=["crates/paragon/src/ui/hud.rs"]).get
        self.assertEqual(train_pick.blame("crates/core/src/world.rs:1\ncrates/paragon/src/ui/hud.rs:2\n", rows, shared), [])


class Output(unittest.TestCase):
    def test_the_lines_printed_end_in_a_newline_alone(self):
        import subprocess
        import tempfile
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as f:
            f.write("1 urgent-a c1\n2 port-b c3\n")
        out = subprocess.run([sys.executable, train_pick.__file__, "lane", f.name], capture_output=True).stdout
        os.unlink(f.name)
        self.assertEqual(out, b"1 urgent-a c1\n")


if __name__ == "__main__":
    unittest.main()
