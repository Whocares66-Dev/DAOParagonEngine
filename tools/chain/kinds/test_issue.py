import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import issue  # noqa: E402


class Closing(unittest.TestCase):
    def test_a_fix_left_to_verify_in_play_keeps_its_issue_open(self):
        self.assertFalse(issue.closes({"verdict": "fixed", "summary": "The cause.\nTo verify in play: the frame time in den211."}))

    def test_a_fix_and_a_close_close_and_nothing_else_does(self):
        self.assertTrue(issue.closes({"verdict": "fixed", "summary": "The cause, the change, the tests."}))
        self.assertTrue(issue.closes({"verdict": "close", "summary": "fixed by 639a7e06"}))
        self.assertFalse(issue.closes({"verdict": "keep", "summary": "a vanilla bug"}))
        self.assertFalse(issue.closes({"verdict": "user", "summary": "", "question": "Which?"}))


if __name__ == "__main__":
    unittest.main()
