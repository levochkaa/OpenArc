"""Split shortcuts exercise distinct native-page and GPUI focus paths."""
import unittest
from unittest.mock import Mock, patch

from windows_check import split_key_steps


class WindowsSplitKeys(unittest.TestCase):
    def setUp(self):
        self.driver = Mock()
        self.steps = {name: (action, wanted) for name, action, wanted in split_key_steps(self.driver)}

    def test_sidebar_step_fails_when_focus_stays_on_the_page(self):
        action, _ = self.steps["split-alt-shift-1"]
        with patch("windows_check.windows", return_value="focus=18 Chrome_WidgetWin_1 active=7 Zed::Window") as send:
            with self.assertRaisesRegex(RuntimeError, "expected focus"):
                action()
        self.driver.take_keyboard.assert_called_once()
        send.assert_called_once_with("focused")

    def test_page_step_clicks_opposite_tab_before_selecting(self):
        action, wanted = self.steps["split-alt-shift-2-page"]
        with patch("windows_check.windows", side_effect=["focus=18 Chrome_WidgetWin_1 active=7 Zed::Window",
                                                         "pressed"]) as send:
            action()
        self.driver.click_page.assert_called_once_with(0.34, 0.56)
        send.assert_called_with("key", "50", "alt+shift")
        self.assertEqual(wanted["shown"], "Blue")

    def test_refused_shortcut_cannot_pass_on_an_already_selected_tab(self):
        action, _ = self.steps["split-alt-shift-prev"]
        with patch("windows_check.windows", side_effect=["focus=7 Zed::Window active=7 Zed::Window", "refused"]):
            with self.assertRaisesRegex(RuntimeError, "could not send"):
                action()
