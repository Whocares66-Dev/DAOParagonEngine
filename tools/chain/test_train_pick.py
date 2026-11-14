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
    def test_a_tool_only_line_goes_first_without_the_code_lines(self):
        rows = [["1", "port-a", "c1"], ["2", "tool-fix", "c2"], ["3", "port-b", "c3"]]
        self.assertEqual(train_pick.lane(rows, files), [["2", "tool-fix", "c2"]])

    def test_every_tool_only_line_goes_in_one_train(self):
        rows = [["1", "tool-a", "c2"], ["2", "port-a", "c1"], ["3", "tool-b", "c2"]]
        self.assertEqual(train_pick.lane(rows, files), [["1", "tool-a", "c2"], ["3", "tool-b", "c2"]])

    def test_an_urgent_line_goes_before_the_tool_lines(self):
        rows = [["1", "tool-a", "c2"], ["2", "urgent-pin", "c4"]]
        self.assertEqual(train_pick.lane(rows, files), [["2", "urgent-pin", "c4"]])

    def test_an_urgent_line_goes_first_and_alone(self):
        rows = [["1", "port-a", "c1"], ["2", "urgent-pin", "c4"]]
        self.assertEqual(train_pick.lane(rows, files), [["2", "urgent-pin", "c4"]])

    def test_the_keepers_rules_lines_go_together_and_alone(self):
        rows = [["1", "tool-a", "c2"], ["2", "rules-lint", "c2"], ["3", "port-a", "c1"], ["4", "rules-gate", "c2"]]
        self.assertEqual(train_pick.lane(rows, files), [["2", "rules-lint", "c2"], ["4", "rules-gate", "c2"]])

    def test_code_lines_go_together(self):
        rows = [["1", "port-a", "c1"], ["2", "port-b", "c3"]]
        self.assertEqual(train_pick.lane(rows, files), rows)


class Blame(unittest.TestCase):
    rows = [["1", "port-a", "c1"], ["2", "port-b", "c3"]]

    def test_names_the_one_batch_whose_file_the_errors_name(self):
        log = "error[E0061]: ...\n --> crates\\paragon\\src\\ui\\hud.rs:12:5\n"
        self.assertEqual(train_pick.blame(log, self.rows, files), [["2", "port-b", "c3"]])

    def test_a_file_named_while_picking_is_not_an_error(self):
        log = ("SKIPPED c9 (conflict: crates/core/src/world.rs )\nPASS fmt\nFAIL workspace clippy and tests\n"
               "thread 't' panicked at crates\\paragon\\src\\ui\\hud.rs:6937:13:\n")
        self.assertEqual(train_pick.blame(log, self.rows, files), [["2", "port-b", "c3"]])

    def test_names_each_batch_that_failed_in_a_file_of_its_own(self):
        both = "crates/core/src/world.rs:1\ncrates/paragon/src/ui/hud.rs:2\n"
        self.assertEqual(train_pick.blame(both, self.rows, files), self.rows)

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

    def test_names_none_when_no_batch_is_named_or_two_changed_a_named_file(self):
        self.assertEqual(train_pick.blame("FAIL tools tests\n", self.rows, files), [])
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
