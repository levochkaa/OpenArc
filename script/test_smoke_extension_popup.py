import json
import unittest
from unittest.mock import Mock, patch

import smoke_test


class ExtensionPopupTests(unittest.TestCase):
    def check_popup(self, *, closed, owner=True, present=True, reported=False, escaped=True):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = Mock(pid=123)
        name = json.loads((smoke_test.FIXTURES / "extension/manifest.json").read_text())["name"]
        smoke.instance.control.side_effect = [f"test-id {name}", "ok",
                                              json.dumps({"extension_popup": True, "extension_popup_escaped": False}),
                                              json.dumps({"extension_popup": reported, "extension_popup_escaped": escaped})]
        smoke.instance.eval.side_effect = ["Page", True, json.dumps({"title": "Page"})]
        smoke.require_window = Mock(return_value={"window_id": 1})
        smoke.start_tab = Mock(return_value="active")
        smoke.select = Mock()
        smoke.focus_extension_fixture = Mock()
        opened = {1: {}, 2: {}}
        remaining = {1: {}} if owner else {}
        smoke.copy_windows = Mock(side_effect=[{1: {}}, opened if present else {1: {}},
                                               remaining if closed else opened])
        smoke.wait_new_window = Mock(return_value={"window_id": 2, "bounds": {"width": 320, "height": 200}})
        smoke.shot = Mock(return_value="popup.png")
        smoke.cua = Mock()
        with patch.object(smoke_test.time, "sleep"), patch.object(smoke_test, "wait_until", lambda read, *_: read()):
            return smoke.check_extension_popup()

    def test_correct_active_tab_is_insufficient_if_escape_leaves_the_panel_open(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "Escape did not close"):
            self.check_popup(closed=False)

    def test_escape_closes_the_extension_popup(self):
        self.assertTrue(self.check_popup(closed=True)["closed_on_escape"])

    def test_escape_must_leave_the_owner_open(self):
        with self.assertRaises(smoke_test.CheckFailed):
            self.check_popup(closed=True, owner=False)

    def test_popup_must_not_have_disappeared_before_escape(self):
        with self.assertRaises(smoke_test.CheckFailed):
            self.check_popup(closed=True, present=False)

    def test_disappearing_window_does_not_replace_the_shell_check(self):
        with self.assertRaises(smoke_test.CheckFailed):
            self.check_popup(closed=True, reported=True)

    def test_focus_loss_after_targeting_cannot_pass_for_escape(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "disappeared without receiving Escape"):
            self.check_popup(closed=True, escaped=False)

    def test_fixture_click_targets_owner_after_dismissing_command_bar(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = Mock(pid=123)
        smoke.instance.control.side_effect = ['{"command_bar": true}', '{"command_bar": false}']
        smoke.out_dir = smoke_test.FIXTURES
        smoke.cua = Mock()
        smoke.cua.call.side_effect = [{}, {"screenshot_width": 800, "screenshot_height": 600}, {}]
        with patch.object(smoke_test, "wait_until", lambda read, *_: read()):
            smoke.focus_extension_fixture({"window_id": 1})
        calls = [entry.args for entry in smoke.cua.call.call_args_list]
        self.assertEqual([name for name, _ in calls], ["press_key", "get_window_state", "click"])
        self.assertTrue(all(args["window_id"] == 1 and args["pid"] == 123 for _, args in calls))
        self.assertEqual((calls[-1][1]["x"], calls[-1][1]["y"]), (560, 450))

    def test_fixture_click_is_not_sent_through_a_covering_bar(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = Mock(pid=123)
        smoke.instance.control.return_value = '{"command_bar": true}'
        smoke.cua = Mock()
        with patch.object(smoke_test, "wait_until", lambda read, *_: read()):
            with self.assertRaisesRegex(smoke_test.CheckFailed, "command bar still covers"):
                smoke.focus_extension_fixture({"window_id": 1})
        smoke.cua.call.assert_called_once_with("press_key", {"pid": 123, "window_id": 1, "key": "escape"})
