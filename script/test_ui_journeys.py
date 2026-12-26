"""The lines `ui_journeys.py --pointer` sends as the system's own clicks, and what `--windowless` makes of its program."""

from __future__ import annotations

import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import ui_journeys  # noqa: E402


class App:
    """Answers `--where` with a place named after the target, and keeps the lines it plays itself."""

    def __init__(self):
        self.lines = []

    def json(self, *arguments, stdin=None):
        if "--where" in arguments:
            return {"target": " ".join(arguments[2:-1]), "x": 10.0, "y": 20.0}
        self.lines.append(stdin.strip())
        return [{"result": {}}]

    def call(self, *arguments):
        assert arguments == ("ui", "wait", "--settled")


class Pointer:
    def __init__(self, moves=0):
        self.sent = []
        self.moves = moves

    def click(self, place, button, count):
        if self.moves:
            self.moves -= 1
            raise ui_journeys.WindowMoved("moved")
        self.sent.append((place["target"], button, count))

    def drag(self, start, end):
        self.sent.append((start["target"], end["target"], end["x"], end["y"]))


class PointerSteps(unittest.TestCase):
    def play(self, lines, pointer):
        app = App()
        path = Path(self.id())
        self.enterContext(unittest.mock.patch.object(ui_journeys, "commands", lambda *_: lines))
        return ui_journeys.play_with_pointer(app, path, "http://site", pointer), app.lines

    def test_presses_and_drags_are_the_pointers_and_the_rest_the_apps(self):
        pointer = Pointer()
        problem, inside = self.play(
            '# note\nclick button "New Tab"\nrclick a.b\ndblclick a.b\ndrag a.b 5,-4\ndrag tab One tab Two\n'
            "press Mod+T\n! click kept\nexpect a.b", pointer)
        self.assertIsNone(problem)
        self.assertEqual(pointer.sent, [
            ("button New Tab", "left", 1), ("a.b", "right", 1), ("a.b", "left", 2),
            ("a.b", "a.b", 15.0, 16.0), ("tab One", "tab Two", 10.0, 20.0)])
        self.assertEqual(inside, ["press Mod+T", "! click kept", "expect a.b"])

    def test_a_press_on_what_a_hover_uncovered_stays_inside(self):
        pointer = Pointer()
        _, inside = self.play("hover row\nclick close\nclick other", pointer)
        self.assertEqual(inside, ["hover row", "click close"])
        self.assertEqual(pointer.sent, [("other", "left", 1)])

    def test_what_the_pointer_cannot_do_stays_inside(self):
        pointer = Pointer()
        lines = ["click a --with Mod", "drag a 5,5 --hold", "move b", "drop", "rclick sidebar", "click a --at 0.5,0.9"]
        self.assertEqual(self.play("\n".join(lines), pointer)[1], lines)
        self.assertEqual(pointer.sent, [])

    def test_a_window_in_motion_is_looked_at_again(self):
        self.assertIsNone(self.play("click a", Pointer(moves=2))[0])
        self.assertIn("moved", self.play("click a", Pointer(moves=9))[0])


class Launches(unittest.TestCase):
    def play(self, text, problems=()):
        path = Path(self.enterContext(tempfile.TemporaryDirectory())) / "a.ui"
        path.write_text(text)
        log = []
        problems = iter(problems)
        self.enterContext(unittest.mock.patch.object(
            ui_journeys, "problem_of", lambda copy, lines: log.append(lines.split()) or next(problems, None)))
        return ui_journeys.play(None, path, "http://site", lambda: log.append("again")), log, path

    def test_a_relaunch_starts_the_copy_again_between_the_parts(self):
        problem, log, path = self.play("press A\nrelaunch\npress B\n")
        self.assertIsNone(problem)
        self.assertEqual(log, [["press", "A"], "again", ["press", "B", "coverage"]])
        self.assertFalse(ui_journeys.shares_a_copy(path))

    def test_a_failure_ends_the_journey_before_the_relaunch(self):
        self.assertEqual(self.play("press A\nrelaunch\npress B\n", ["gone"])[:2], ("gone", [["press", "A"]]))

    def test_the_line_that_asks_for_a_persons_copy_is_no_command(self):
        _, log, path = self.play("as-person\npress A\n")
        self.assertEqual(log, [["press", "A", "coverage"]])
        self.assertEqual(ui_journeys.needs(path), {"as-person"})
        self.assertFalse(ui_journeys.shares_a_copy(path))


class Systems(unittest.TestCase):
    def plays(self, text, system, platforms=("macos-gpui", "linux")):
        path = Path(self.enterContext(tempfile.TemporaryDirectory())) / "a.ui"
        path.write_text(text)
        with unittest.mock.patch.object(ui_journeys.sys, "platform", system):
            return ui_journeys.plays_here(path, {"a": list(platforms)})

    def test_a_file_for_some_systems_stays_out_of_the_others(self):
        self.assertTrue(self.plays("press A\n", "linux"))
        self.assertFalse(self.plays("press A\n", "win32"))
        self.assertFalse(self.plays("on macos-gpui windows\npress A\n", "linux"))
        self.assertTrue(self.plays("as-person\non macos-gpui\npress A\n", "darwin"))

    def test_the_line_that_names_them_is_no_need_and_no_command(self):
        path = Path(self.enterContext(tempfile.TemporaryDirectory())) / "a.ui"
        path.write_text("on macos-gpui\npress A\n")
        self.assertTrue(ui_journeys.shares_a_copy(path))
        self.assertEqual(ui_journeys.commands(path, "http://site").split("\n")[0], "press A")


class SystemLines(unittest.TestCase):
    def test_a_line_for_some_systems_is_a_comment_to_the_others(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "a.ui"
            path.write_text("on macos-gpui: press A\non windows linux: press B\npress C\n")
            for system, lines in (("macos-gpui", ["press A", "# press B", "press C"]),
                                  ("linux", ["# press A", "press B", "press C"])):
                self.assertEqual(ui_journeys.commands(path, "http://site", system).split("\n")[:3], lines)
            self.assertEqual(ui_journeys.systems(path), [])


class Windowless(unittest.TestCase):
    def play(self, script):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        program, journey = folder / "program", folder / "a-journey.ui"
        program.write_text(f"#!/bin/sh\n{script}\n")
        program.chmod(0o755)
        journey.write_text("openarc open {site}/red.html\n")
        return ui_journeys.play_windowless(journey, program, folder, False)[0]

    def test_a_program_that_ends_well_passed_the_journey(self):
        # It gets the site's address, and a home of its own that it runs in.
        self.assertIsNone(self.play(f'for file; do :; done; grep -q "http://{ui_journeys.HOST}" "$file" && '
                                    '[ "$HOME" -ef . ]'))

    def test_a_failure_says_what_went_wrong_and_where_its_picture_is(self):
        problem = self.play('while [ "$1" != --failure ]; do shift; done; touch "$2"; echo "step 1: gone"; exit 1')
        self.assertTrue(problem.startswith("step 1: gone\n"))
        self.assertTrue(problem.endswith("a-journey.png"))

    def test_a_crash_shows_its_last_words(self):
        self.assertEqual(self.play("echo panicked >&2; exit 101"), "panicked")


if __name__ == "__main__":
    unittest.main()
