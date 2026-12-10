"""paragon_compare (#84): python -m unittest tools/test_paragon_mcp.py (needs Pillow, as the tool does)."""

import os
import sys
import tempfile
import unittest
from unittest.mock import DEFAULT, call, patch

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import paragon_mcp  # noqa: E402

try:
    from PIL import Image
except ImportError:  # the tool itself refuses without it
    Image = None


@unittest.skipIf(Image is None, "Pillow is not installed")
class Compare(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        picture = os.path.join(folder.name, "frame.png")
        Image.new("RGB", (64, 40)).save(picture)

        patcher = patch.multiple(
            paragon_mcp, game=DEFAULT, eluvian=DEFAULT, rpc=DEFAULT, paragon_interface_hidden=DEFAULT,
            screenshot=DEFAULT,
        )
        self.endpoints = patcher.start()
        self.addCleanup(patcher.stop)
        self.endpoints["game"].return_value = {"root": folder.name, "port": 15702}
        self.endpoints["paragon_interface_hidden"].return_value = False
        self.endpoints["screenshot"].return_value = {"path": picture}
        self.game_replies = {
            "photocam_state": {"on": False},
            "photocam_toggle": {},
            "photocam_pose": {"fovDegrees": 42.5},
            "screenshot": {"file": picture},
        }
        self.paragon_replies = {
            "paragon/status": {"paused": False},
            "paragon/pause": {},
            "paragon/camera": {"fov": 42.500004},
        }
        self.endpoints["eluvian"].side_effect = lambda name, *args, **kwargs: self.game_replies[name]
        self.endpoints["rpc"].side_effect = lambda name, *args, **kwargs: self.paragon_replies[name]
        self.view = {"eye": [1, 2, 3], "target": [4, 5, 6], "eluvianPort": 8930}

    def test_omitted_fov_uses_photocams_reported_fov(self):
        result = paragon_mcp.compare(self.view)
        self.endpoints["eluvian"].assert_any_call(
            "photocam_pose", {"eye": self.view["eye"], "lookAt": self.view["target"]}, port=8930,
        )
        self.endpoints["rpc"].assert_any_call(
            "paragon/camera", {"position": self.view["eye"], "target": self.view["target"], "fov": 42.5}, port=15702,
        )
        self.assertEqual(result["meanDifference"], [0.0, 0.0, 0.0])

    def test_explicit_fov_uses_photocams_clamped_fov(self):
        self.game_replies["photocam_pose"] = {"fovDegrees": 120}
        self.paragon_replies["paragon/camera"] = {"fov": 120}
        paragon_mcp.compare({**self.view, "fov": 150})
        self.endpoints["eluvian"].assert_any_call(
            "photocam_pose", {"eye": self.view["eye"], "lookAt": self.view["target"], "fovDegrees": 150}, port=8930,
        )
        self.endpoints["rpc"].assert_any_call(
            "paragon/camera", {"position": self.view["eye"], "target": self.view["target"], "fov": 120}, port=15702,
        )

    def test_invalid_photocam_fov_stops_before_capture(self):
        eluvian = self.endpoints["eluvian"]
        for reply in ({}, {"fovDegrees": float("nan")}, {"fovDegrees": True}):
            with self.subTest(reply=reply):
                eluvian.reset_mock()
                self.game_replies["photocam_pose"] = reply
                with self.assertRaisesRegex(RuntimeError, "photocam_pose.*vertical FOV"):
                    paragon_mcp.compare(self.view)
                self.assertNotIn("screenshot", [record.args[0] for record in eluvian.call_args_list])
                self.assertEqual(eluvian.call_args, call("photocam_toggle", {"on": False}, port=8930))
                self.endpoints["rpc"].assert_not_called()

    def test_paragon_fov_must_match_before_capture(self):
        for reply in ({"fov": 60}, {"fov": None}):
            with self.subTest(reply=reply):
                self.paragon_replies["paragon/camera"] = reply
                with self.assertRaisesRegex(RuntimeError, "paragon/camera.*vertical FOV"):
                    paragon_mcp.compare(self.view)
                self.endpoints["screenshot"].assert_not_called()
                self.assertEqual(self.endpoints["rpc"].call_args, call("paragon/pause", {"paused": False}, port=15702))
                self.assertEqual(
                    self.endpoints["paragon_interface_hidden"].call_args,
                    call(self.endpoints["game"].return_value, False),
                )


@unittest.skipIf(Image is None, "Pillow is not installed")
class Compose(unittest.TestCase):
    def test_the_pair_is_the_game_left_and_paragon_right_at_the_games_size(self):
        vanilla = Image.new("RGB", (160, 100), (200, 10, 10))
        paragon = Image.new("RGB", (320, 200), (10, 10, 200))
        pair, difference, mean = paragon_mcp.compose(vanilla, paragon)
        self.assertEqual(pair.size, (320, 100))
        self.assertEqual(difference.size, (160, 100))
        self.assertEqual(pair.getpixel((10, 50)), (200, 10, 10))
        self.assertEqual(pair.getpixel((170, 50)), (10, 10, 200))
        self.assertEqual([round(m) for m in mean], [190, 0, 190])

    def test_the_same_picture_differs_nowhere(self):
        picture = Image.new("RGB", (64, 40), (90, 120, 30))
        picture.putpixel((5, 5), (255, 255, 255))
        _, difference, mean = paragon_mcp.compose(picture, picture.copy(), (64, 40))
        self.assertEqual(difference.getbbox(), None)
        self.assertEqual(mean, [0.0, 0.0, 0.0])

    def test_a_difference_is_where_the_pictures_differ(self):
        vanilla = Image.new("RGB", (64, 40))
        paragon = vanilla.copy()
        paragon.putpixel((30, 20), (40, 0, 0))
        _, difference, _ = paragon_mcp.compose(vanilla, paragon)
        self.assertEqual(difference.getbbox(), (30, 20, 31, 21))
        self.assertEqual(difference.getpixel((30, 20)), (40, 0, 0))

    def test_another_aspect_is_refused(self):
        # The same vertical field of view shows a wider view in the wider window: the two cannot be differenced.
        with self.assertRaises(RuntimeError):
            paragon_mcp.compose(Image.new("RGB", (160, 100)), Image.new("RGB", (160, 90)))

    def test_a_given_size_is_both_pictures_size(self):
        pair, difference, _ = paragon_mcp.compose(Image.new("RGB", (160, 100)), Image.new("RGB", (320, 200)), (80, 50))
        self.assertEqual(pair.size, (160, 50))
        self.assertEqual(difference.size, (80, 50))


if __name__ == "__main__":
    unittest.main()
