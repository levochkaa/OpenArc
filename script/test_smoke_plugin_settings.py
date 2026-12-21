import unittest
from unittest.mock import Mock, patch

import smoke_test


def capture(top):
    field = {"label": "Greeting", "role": "AXTextField",
             "screenshot_frame": {"x": 460, "y": top, "w": 190, "h": 26}}
    return {"screenshot_width": 680, "screenshot_height": 650, "elements": [field]}


@patch("smoke_test.time.sleep")
@patch("smoke_test.run")
class PluginSettingsTests(unittest.TestCase):
    def setUp(self):
        self.smoke = object.__new__(smoke_test.SmokeTest)
        self.smoke.instance = Mock(pid=123)
        self.smoke.cua = Mock()

    def test_scroll_and_click_the_new_frame_before_typing(self, run, _sleep):
        self.smoke.cua.call.side_effect = [capture(1108), {}, capture(208), {}]
        self.smoke.edit_plugin_greeting(72)
        calls = self.smoke.cua.call.call_args_list
        self.assertEqual([c.args[0] for c in calls], ["get_window_state", "scroll", "get_window_state", "click"])
        self.assertEqual(calls[-1].args[1], {"pid": 123, "window_id": 72, "x": 555, "y": 221})
        keys = run.call_args.args[0]
        self.assertEqual(keys[3:6], ["post", "123", "cmd+a"])
        self.assertEqual(keys[-1], "return")

    def test_never_type_if_the_field_stays_clipped(self, run, _sleep):
        self.smoke.cua.call.return_value = capture(1108)
        with self.assertRaisesRegex(RuntimeError, "outside"):
            self.smoke.edit_plugin_greeting(72)
        run.assert_not_called()
        self.assertNotIn("click", [c.args[0] for c in self.smoke.cua.call.call_args_list])
