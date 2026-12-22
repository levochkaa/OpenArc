import json
import unittest
from unittest.mock import Mock, patch

import smoke_test


class ExtensionPopupTests(unittest.TestCase):
    def check_popup(self, *, closed, owner=True, present=True, reported=False, escaped=True,
                    reopened_at=2, reopened_url="http://localhost/page", delayed=False, clipped=False,
                    provisional=False, partial=False, resizing=False, background_opened=False):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = Mock(pid=123)
        name = json.loads((smoke_test.FIXTURES / "extension/manifest.json").read_text())["name"]
        smoke.instance.control.side_effect = [
            f"test-id {name}", "ok",
            json.dumps({"extension_popup": True, "extension_popup_escaped": False}),
            json.dumps({"extension_popup": reported, "extension_popup_escaped": escaped}),
        ] * 2
        url = "http://localhost/page"
        layout = {"viewport": [260, 25] if clipped else [276, 42], "content": [268, 42]}
        if provisional:
            layout = {"viewport": [320, 200], "content": [320, 200]}
        if partial:
            layout = {"viewport": [320, 42], "content": [320, 42]}
        first = json.dumps({"title": "Page", "count": 1, "url": url, "at": 1, **layout})
        second = json.dumps({"title": "Page", "count": 1, "url": reopened_url, "at": reopened_at, **layout})
        midway = json.dumps({**json.loads(first), "viewport": [276, 100], "content": [276, 100]})
        answers = iter([None, midway if resizing else first, first, first] +
                       ([first] if delayed else []) + [second] * 5)

        def evaluate(script, _tab):
            if script == "document.title":
                return "Page"
            if script == "location.href":
                return url
            if "data-smoke-open-popup" in script:
                return json.dumps({"opened": True} if background_opened else
                                  {"opened": False, "error": "Could not find an active browser window."})
            if "smoke-open-popup" in script:
                return True
            if "getAttribute" in script:
                return next(answers)
            self.assertIn("smoke-popup-refresh", script)
            return True

        smoke.instance.eval.side_effect = evaluate
        smoke.require_window = Mock(return_value={"window_id": 1})
        smoke.start_tab = Mock(return_value="active")
        smoke.select = Mock()
        smoke.focus_extension_fixture = Mock()
        opened = {1: {}, 2: {"window_id": 2, "bounds": {"width": 276, "height": 42}}}
        remaining = {1: {}} if owner else {}
        smoke.copy_windows = Mock(side_effect=[{1: {}}, opened if present else {1: {}},
                                               remaining if closed else opened] * 2)
        smoke.wait_new_window = Mock(return_value={"window_id": 2, "bounds": {"width": 320, "height": 200}})
        smoke.shot = Mock(return_value="popup.png")
        smoke.cua = Mock()

        def poll(read, *_):
            return any(read() for _ in range(5)) if read.__name__ == "fresh_report" else read()

        with (patch.object(smoke_test.time, "sleep"), patch.object(smoke_test, "run") as send,
              patch.object(smoke_test, "wait_until", poll)):
            result = smoke.check_extension_popup()
        self.assertEqual([call.args[0][-3:] for call in send.call_args_list], [["escape", "123", "2"]] * 2)
        smoke.select.assert_called_once_with("active")
        smoke.focus_extension_fixture.assert_called_once_with({"window_id": 1})
        return result

    def test_the_initial_viewport_does_not_prove_the_panel_fits(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "provisional size"):
            self.check_popup(closed=True, provisional=True)

    def test_a_height_change_alone_is_not_a_fitted_panel(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "provisional size"):
            self.check_popup(closed=True, partial=True)

    def test_capture_uses_the_settled_native_window_and_content(self):
        result = self.check_popup(closed=True, resizing=True)
        for item in (result["first"], result):
            self.assertEqual(item["window"]["bounds"], {"width": 276, "height": 42})
            self.assertEqual(item["popup_report"]["viewport"], [276, 42])

    def test_clipped_status_fails_even_if_escape_works(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "does not fit"):
            self.check_popup(closed=True, clipped=True)

    def test_reopened_popup_requires_a_fresh_report(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "previous action"):
            self.check_popup(closed=True, reopened_at=1)

    def test_worker_can_publish_its_result_after_a_stale_reply(self):
        self.assertEqual(self.check_popup(closed=True, delayed=True)["popup_report"]["at"], 2)

    def test_same_title_on_another_page_does_not_count(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "expected just the active tab"):
            self.check_popup(closed=True, reopened_url="http://localhost/other")

    def test_correct_active_tab_is_insufficient_if_escape_leaves_the_panel_open(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "Escape did not close"):
            self.check_popup(closed=False)

    def test_background_extension_cannot_open_a_window(self):
        with self.assertRaisesRegex(smoke_test.CheckFailed, "must reject a background window"):
            self.check_popup(closed=True, background_opened=True)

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
