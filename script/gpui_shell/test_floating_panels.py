"""A floating panel's picture: its corners and edges must show the window's background."""

import unittest

from PIL import Image, ImageDraw

import checks

WINDOW = (32, 32, 32)
PAGE = (255, 255, 255)
# A panel 5 pt from the window's edges at 1.5 pixels a point, in a picture whose content starts at (11, 45).
ORIGIN = (11, 45)
SCALE = 1.5
PART = (5., 5., 228., 400., 12.)


def picture(fill, rounded: bool) -> Image.Image:
    """A window with a page 10 pt in and the panel over it, filled with `fill`, its corners cut or square."""
    image = Image.new("RGB", (700, 700), WINDOW)
    draw = ImageDraw.Draw(image)
    draw.rectangle((ORIGIN[0] + 15, ORIGIN[1] + 15, 650, 640), fill=PAGE)
    left, top = ORIGIN[0] + round(PART[0] * SCALE), ORIGIN[1] + round(PART[1] * SCALE)
    right, bottom = ORIGIN[0] + round((PART[0] + PART[2]) * SCALE), ORIGIN[1] + round((PART[1] + PART[3]) * SCALE)
    box = (left, top, right - 1, bottom - 1)
    if rounded:
        draw.rounded_rectangle(box, radius=round(PART[4] * SCALE), fill=fill, outline=(70, 70, 70))
    else:
        draw.rectangle(box, fill=fill)
        draw.rounded_rectangle(box, radius=round(PART[4] * SCALE), outline=(70, 70, 70))
    return image


class FloatingPanelTests(unittest.TestCase):
    def problems(self, image: Image.Image) -> list[str]:
        return checks.floating_panel_problems(image, ORIGIN, SCALE, PART)

    def test_a_panel_on_the_windows_background_with_cut_corners_passes(self):
        self.assertEqual(self.problems(picture(WINDOW, rounded=True)), [])

    def test_a_square_fill_shows_in_every_corner_and_inside_the_edge(self):
        problems = self.problems(picture((0, 0, 0), rounded=False))
        self.assertEqual(len(problems), 5)
        for corner in ("top left", "top right", "bottom left", "bottom right"):
            self.assertTrue(any(f"its {corner} corner" in problem for problem in problems), corner)

    def test_a_fill_of_its_own_fails_even_with_cut_corners(self):
        problems = self.problems(picture((0, 0, 0), rounded=True))
        self.assertEqual(len(problems), 1)
        self.assertIn("inside its edge", problems[0])

    def test_a_blurred_backgrounds_grain_is_one_background(self):
        image = picture(WINDOW, rounded=True)
        near = tuple(channel + checks.SAME_BACKGROUND for channel in WINDOW)
        ImageDraw.Draw(image).point((ORIGIN[0] + round(PART[0] * SCALE) + 3, ORIGIN[1] + round(PART[1] * SCALE) + 3), near)
        self.assertEqual(self.problems(image), [])

    def test_a_panel_too_small_to_look_at_is_a_problem(self):
        self.assertEqual(len(checks.floating_panel_problems(picture(WINDOW, True), ORIGIN, SCALE, (5., 5., 228., 400., 2.))), 1)

    def test_a_panel_at_the_windows_other_edge_is_held_to_the_margin_there(self):
        # A point a pixel: the panel 5 px from the right edge of a window 600 px wide, the page from 10 to 590.
        image = Image.new("RGB", (600, 500), WINDOW)
        draw = ImageDraw.Draw(image)
        draw.rectangle((10, 10, 589, 489), fill=PAGE)
        part = (295., 5., 300., 490., 12.)
        draw.rounded_rectangle((295, 5, 594, 494), radius=12, fill=WINDOW, outline=(70, 70, 70))
        self.assertEqual(checks.floating_panel_problems(image, (0, 0), 1., part), [])
        draw.rectangle((295, 5, 594, 494), fill=(0, 0, 0))
        self.assertEqual(len(checks.floating_panel_problems(image, (0, 0), 1., part)), 5)


if __name__ == "__main__":
    unittest.main()
