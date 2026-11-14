"""paragon_compare's composition (#84): python -m unittest tools/test_paragon_mcp.py (needs Pillow, as the tool does)."""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import paragon_mcp  # noqa: E402

try:
    from PIL import Image
except ImportError:  # the tool itself refuses without it
    Image = None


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
