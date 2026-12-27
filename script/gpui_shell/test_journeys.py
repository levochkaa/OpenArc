"""The regression journeys inside a scenario: whose pointer presses where, and what reaches the host."""
import base64
import shlex
import subprocess
import unittest
from unittest.mock import Mock, patch

import checks
import desktop_scenes
import journeys
import linux_check
import windows_check

MAIN = {"window": "OpenArc", "x": 90, "y": 20, "left": 100, "top": 50, "width": 1200, "height": 800, "scale": 1.5}
MENU = {"window": "", "x": 30, "y": 12, "left": 340, "top": 260, "width": 200, "height": 300, "scale": 1.5}


class PointerTests(unittest.TestCase):
    def setUp(self):
        self.driver = Mock()
        self.copy = Mock()
        self.copy.json.return_value = MAIN
        self.pointer = journeys.DriverPointer(self.driver, self.copy)

    def test_a_place_in_the_main_window_stays_as_it_is(self):
        self.pointer.click(MAIN)
        self.driver.person_click.assert_called_once_with(90, 20, 1.5, "left")

    def test_a_place_in_another_window_counts_from_the_main_one(self):
        self.pointer.click(MENU, "right")
        self.driver.person_click.assert_called_once_with(30 + 340 - 100, 12 + 260 - 50, 1.5, "right")

    def test_a_drag_moves_both_its_ends(self):
        self.pointer.drag(MENU, {**MENU, "x": 40, "y": 112})
        self.driver.person_drag.assert_called_once_with((270, 222), (280, 322), 1.5)

    def test_a_window_left_of_and_above_the_main_one_counts_back(self):
        self.pointer.click({**MENU, "left": 40, "top": 10})
        self.driver.person_click.assert_called_once_with(-30, -28, 1.5, "left")

    def test_the_main_window_is_asked_for_before_a_menu_can_be_open(self):
        self.pointer.click(MENU)
        self.pointer.click(MENU)
        self.copy.json.assert_called_once_with("ui", "click", "browser.sidebar.toggle", "--where")

    def test_a_double_click_is_refused(self):
        with self.assertRaises(RuntimeError):
            self.pointer.click(MAIN, count=2)


class HostTests(unittest.TestCase):
    def call(self, platform, *arguments, stdin=None):
        driver = platform.__new__(platform)
        with patch.object(subprocess, "run", return_value=Mock(stdout="[]", stderr="")) as run:
            driver.agent_call(*arguments, stdin=stdin)
        return run.call_args

    def test_linux_gets_the_words_and_the_input_as_they_are(self):
        called = self.call(linux_check.Linux, "ui", "click", "button", "It's Red", stdin="wait --settled\n")
        self.assertEqual(shlex.split(called.args[0][-1])[-4:], ["ui", "click", "button", "It's Red"])
        self.assertEqual(called.kwargs["input"], "wait --settled\n")

    def test_no_session_so_that_a_journey_may_close_the_tabs(self):
        self.assertIn(" OPENARC_SESSION= ", self.call(linux_check.Linux, "close").args[0][-1])
        self.assertIn("OPENARC_SESSION = '';", self.call(windows_check.Windows, "close").args[0][-1])
        self.assertIn("OPENARC_SESSION = '';", self.call(windows_check.Windows, "ui", stdin="x").args[0][-1])

    def test_powershell_gets_quoted_words_and_pipes_the_input(self):
        text = "click button \"Edit Icon…\"\n"
        script = self.call(windows_check.Windows, "ui", "run", "It's & Red", stdin=text).args[0][-1]
        self.assertIn("openarc.exe' 'ui' 'run' 'It''s & Red' 2>&1", script)
        encoded = script.split("FromBase64String('")[1].split("'")[0]
        self.assertEqual(base64.b64decode(encoded).decode(), text)
        self.assertLess(script.index("OPENARC_AGENT_SOCKET"), script.index("FromBase64String"))
        self.assertLess(script.index("FromBase64String"), script.index("openarc.exe"))


class SpaceTests(unittest.TestCase):
    def test_the_scenario_s_spaces_and_folders_go_and_the_first_space_stays(self):
        spaces, folders, shown, asked = ["default-space", "TABS", "EMPTY"], ["FOLDER"], [], []
        controls = lambda: [*(f"browser.sidebar.select-space.{space}" for space in spaces),  # noqa: E731
                            *(f"browser.sidebar.folder.{folder}" for folder in folders), *asked]

        def call(*arguments):
            if arguments[:2] == ("space", "select"):
                shown.append(arguments[2])
            return Mock(stdout="\n".join(controls()))

        def read(*arguments):
            if arguments == ("spaces",):
                return [{"id": space} for space in spaces]
            if arguments[:2] == ("ui", "rclick"):
                self.assertIn(arguments[2], controls())
                shown.append(arguments[2].rpartition(".")[2])
            elif arguments[-1] == "Delete Space" and shown[-1] == "TABS":
                asked.append("browser.dialog")
            elif arguments[-1] in ("Delete Space", "Delete"):
                asked.clear()
                (spaces if shown[-1] in spaces else folders).remove(shown[-1])
            return {}

        journeys.one_space(Mock(call=call, json=read))
        self.assertEqual((spaces, folders), (["default-space"], []))
        self.assertEqual(shown, ["TABS", "TABS", "EMPTY", "EMPTY", "default-space", "FOLDER"])


class PinnedTests(unittest.TestCase):
    def test_pinned_tabs_and_favorites_go_and_the_others_stay_for_clear(self):
        pinned = {"PIN": True, "FAVORITE": True, "ELSEWHERE": True, "TODAY": False}
        rows, pressed = ["PIN", "FAVORITE", "TODAY"], []

        def call(*arguments):
            # `pin` takes a pinned tab out and leaves a favorite, and a tab of another Space.
            if arguments == ("pin", "PIN"):
                pinned["PIN"] = False
            return Mock(stdout="\n".join(f"button #browser.sidebar.tab.{row}" for row in rows))

        def read(*arguments):
            if arguments == ("tabs",):
                return [{"id": tab, "pinned": state} for tab, state in pinned.items()]
            pressed.append(arguments)
            pinned["FAVORITE"] = False
            return {}

        copy = Mock(call=call, json=read)
        with patch.object(journeys.time, "sleep"):
            self.assertTrue(journeys.let_go(copy))
        self.assertEqual(pressed, [("ui", "rclick", "browser.sidebar.tab.FAVORITE"),
                                   ("ui", "click", "menuitem", "Remove Favorite")])
        # The other Space's stays pinned, and the next journey does not look for it again.
        self.assertFalse(journeys.let_go(copy))


class StepTests(unittest.TestCase):
    def setUp(self):
        self.driver = Mock(site="pages.localhost:1", agent_cli=lambda *_: "")
        self.driver.name = "windows"
        self.driver.state.return_value = {"sidebar": True, "toolbar": False}
        self.steps = checks.journey_steps(self.driver)

    def test_only_the_person_steps_press_with_the_system_pointer(self):
        with patch.object(journeys, "play", return_value=None) as play:
            for _, action, _ in self.steps:
                action()
        self.assertEqual(len(self.steps), 2 * len(journeys.names_on("windows")))
        for (name, _, _), called in zip(self.steps, play.call_args_list):
            self.assertIs(called.args[3], self.driver if name.startswith("person-") else None)

    def test_a_failed_journey_fails_its_step(self):
        with patch.object(journeys, "play", return_value="step 2: nothing is there"):
            with self.assertRaisesRegex(RuntimeError, "nothing is there"):
                self.steps[0][1]()

    def test_the_host_s_journeys_and_lines_wherever_the_scenario_runs(self):
        self.assertIn("window-no-title-strip", journeys.names_on("macos-gpui"))
        self.assertNotIn("window-no-title-strip", journeys.names_on("windows"))
        with patch.object(journeys.DriverCopy, "clear"), patch.object(journeys, "let_go", return_value=False), \
                patch.object(journeys, "one_space"), \
                patch.object(journeys.ui_journeys, "play", return_value=None) as play:
            self.steps[0][1]()
        self.assertEqual(play.call_args.kwargs["system"], "windows")

    def test_each_journey_finds_the_sidebar_shown_and_the_toolbar_hidden(self):
        self.driver.state.return_value = {"sidebar": False, "toolbar": True}
        with patch.object(journeys, "play", return_value=None):
            self.steps[0][1]()
            self.steps[1][1]()
        pressed = [call.args[0] for call in self.driver.command.call_args_list if "Toggle" in call.args[0]]
        self.assertEqual(pressed, ["action openarc::ToggleSiteToolbar", "action openarc::ToggleSidebar"] * 2)

    def test_a_full_run_leaves_the_pointer_out_and_its_area_plays_it(self):
        table = desktop_scenes.SCENARIO
        steps = [("window", None, None), *self.steps]
        pointer = {name for name, _, _ in self.steps if name.startswith(journeys.POINTER_STEP)}
        played, left_out = checks.chosen(steps, checks.Choice(), table)
        self.assertEqual(set(left_out), pointer)
        self.assertFalse(played & pointer)
        area, _ = checks.chosen(steps, checks.choice(["--area=person-journeys"]), table)
        self.assertEqual(area, {"window"} | pointer)
        one, _ = checks.chosen(steps, checks.choice([min(pointer)]), table)
        self.assertEqual(one, {"window", min(pointer)})


if __name__ == "__main__":
    unittest.main()
