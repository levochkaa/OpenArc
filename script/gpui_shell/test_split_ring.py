"""The focused Split View pane's ring in a picture: it must show on every side, and the page inside it."""

import unittest

from PIL import Image, ImageDraw

import checks

ORIGIN = (11, 45)
SCALE = 1.5
PART = (240., 10., 300., 400., 10., 2.)
PAGE = (0, 0, 255)


def picture(page_covers: bool) -> Image.Image:
    """A pane with a white bar 40 pt high, its page under that and the ring, which the page covers or leaves."""
    image = Image.new("RGB", (900, 700), (230, 230, 230))
    draw = ImageDraw.Draw(image)
    left, top = ORIGIN[0] + round(PART[0] * SCALE), ORIGIN[1] + round(PART[1] * SCALE)
    right, bottom = left + round(PART[2] * SCALE) - 1, top + round(PART[3] * SCALE) - 1
    page = (left, top + 60, right, bottom)
    draw.rectangle((left, top, right, bottom), fill=(255, 255, 255))
    if not page_covers:
        draw.rectangle(page, fill=PAGE)
    draw.rounded_rectangle((left, top, right, bottom), radius=15, outline=(0, 0, 0), width=3)
    if page_covers:
        draw.rectangle(page, fill=PAGE)
    return image


class SplitRingTests(unittest.TestCase):
    def test_a_ring_round_the_whole_pane_passes(self):
        self.assertEqual(checks.split_ring_problems(picture(False), ORIGIN, SCALE, PART), [])

    def test_a_page_over_the_ring_is_found_on_its_three_sides(self):
        problems = checks.split_ring_problems(picture(True), ORIGIN, SCALE, PART)
        self.assertEqual([problem.split("pane's ")[1].split(" ")[0] for problem in problems],
                         ["left", "right", "bottom"])


if __name__ == "__main__":
    unittest.main()
