import json
import unittest
from unittest.mock import Mock, patch

import smoke_test


class ExtensionPopupTests(unittest.TestCase):
    def check_popup(self, *, closed, owner=True, present=True, reported=False):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = Mock(pid=123)
        name = json.loads((smoke_test.FIXTURES / "extension/manifest.json").read_text())["name"]
        smoke.instance.control.side_effect = [f"test-id {name}", "ok",
                                              json.dumps({"extension_popup": True}),
                                              json.dumps({"extension_popup": reported})]
        smoke.instance.eval.side_effect = ["Page", True, json.dumps({"title": "Page"})]
        smoke.require_window = Mock(return_value={"window_id": 1})
        smoke.start_tab = Mock(return_value="active")
        smoke.select = Mock()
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
