"""The same shortcut must reach the page before it can open Settings."""
import unittest
from unittest.mock import Mock, patch

import windows_check as win
from windows_check import page_key_steps


class WindowsPageKeys(unittest.TestCase):
    def setUp(self):
        self.driver = Mock(engine="ladybird", local_site="127.0.0.1:47731")
        self.steps = {name: (action, wanted) for name, action, wanted in page_key_steps(self.driver)}
        self.state = dict(url="http://127.0.0.1:47731/engine-comma.html", shown="Passed Ctrl+,")

    def test_dispatch_requires_focus_in_the_selected_engine(self):
        press, _ = self.steps["page-key-kept"]
        with patch("windows_check.windows", return_value="focus=7 Chrome_WidgetWin_1 active=8 Zed::Window") as send:
            with self.assertRaisesRegex(RuntimeError, "expected focus"):
                press()
            send.assert_called_once_with("focused")
        with patch("windows_check.windows", side_effect=["focus=7 OpenArcLadybirdPage active=8 Zed::Window",
                                                         "pressed"]) as send:
            press()
            send.assert_called_with("key", "188", "ctrl")

    @patch("windows_check.verify_engine", return_value=[])
    def test_settings_alone_does_not_prove_the_page_received_the_shortcut(self, _):
        _, check = self.steps["page-key-passed"]
        with patch("windows_check.windows", return_value="shown 21"):
            self.assertTrue(check({**self.state, "shown": "Kept Ctrl+,"}))
            self.assertEqual(check(self.state), [])

    @patch("windows_check.verify_engine", return_value=[])
    def test_no_settings_in_the_first_pass_requires_a_confirmed_observation(self, _):
        _, check = self.steps["page-key-kept"]
        state = {**self.state, "shown": "Kept Ctrl+,"}
        with patch("windows_check.windows", side_effect=["shown 21", "", "none"]):
            self.assertTrue(check(state))
            self.assertTrue(check(state))
            self.assertEqual(check(state), [])


class TakeKeyboardTests(unittest.TestCase):
    """The click on the sidebar's empty place, which gives the shell's window the keyboard."""

    def pressed(self, before: dict, after: dict) -> list[str]:
        driver = win.Windows()
        commands = Mock(return_value="error")
        with patch.object(win, "windows"), patch.object(driver, "window", return_value=(2000, 1200)), \
                patch.object(driver, "rest"), patch.object(driver, "state", side_effect=[before, after]), \
                patch.object(driver, "command", commands):
            driver.take_keyboard()
        return [call.args[0] for call in commands.call_args_list]

    def test_a_page_that_renames_itself_is_still_the_tab_shown(self):
        page = "http://127.0.0.1/engine-extension.html"
        self.assertEqual(self.pressed(dict(shown="Popup 11", url=page), dict(shown="Popup 10", url=page)), [])

    def test_a_click_that_chose_another_tab_goes_back(self):
        red, blue = dict(shown="Red", url="http://a.test/red"), dict(shown="Blue", url="http://a.test/blue")
        self.assertEqual(self.pressed(red, blue), ["press-tab Red", "tab-anchor Red"])

