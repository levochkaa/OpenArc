"""Offline checks for returning keyboard input to a split pane after editing its address."""

import unittest
from unittest.mock import Mock

import parity as runner


class AddressFocusTests(unittest.TestCase):
    step = next(s for s in runner.ADDRESS_STEPS if s["name"] == "address-split-page-key")

    def copy(self, kind, titles, editor=False):
        def elements(prefix):
            if prefix == "browser.command.":
                return [{"id": "browser.command.current-page-query"}] if editor else []
            self.assertEqual(prefix, "browser.sidebar.split-member.")
            return [{"id": prefix + str(i), "label": title} for i, title in enumerate(titles)] + [
                {"id": prefix + "close.1", "label": "Close"}]

        copy = runner.Copy(kind)
        copy.elements = Mock(side_effect=elements)
        copy.keys = Mock(return_value=1.0)
        return copy

    def test_post_to_fixture_only_after_escape(self):
        panes = ["Address Orange", "Address Blue"]
        for editor, titles in ((True, panes), (False, ["Other"]), (False, panes)):
            copy = self.copy("gpui", titles, editor)
            problem = runner.act(self.step, copy)
            if editor or titles != panes:
                self.assertTrue(problem)
                copy.keys.assert_not_called()
            else:
                self.assertIsNone(problem)
                copy.keys.assert_called_once_with(["b"], post=True)

    def test_each_shell_must_send_the_key_only_to_the_new_pane(self):
        for titles in (["Address Orange B", "Address Blue"], ["Address Orange", "Address Blue"],
                       ["Address Orange", "Address Blue B"], ["Address Orange B", "Address Blue B"]):
            copies = (self.copy("appkit", titles), self.copy("gpui", titles))
            result = {}
            runner.check_address_field(self.step, copies, result)
            for copy in copies:
                self.assertEqual(copy.kind + "_page_key_problem" in result, titles != ["Address Orange B", "Address Blue"])

    def test_focus_failure_is_visible_even_if_the_images_match(self):
        copies = (self.copy("appkit", ["Address Orange B", "Address Blue"]),
                  self.copy("gpui", ["Address Orange", "Address Blue"]))
        result = {"differs": 0.0}
        runner.check_address_field(self.step, copies, result)
        self.assertEqual(runner.outcome(result), "wrong keyboard focus in gpui")

    def test_sidebar_controls_leave_the_tree_and_return_when_pinned(self):
        copy = runner.Copy("appkit")
        page = [{"id": "browser.split.pane-bar.close.1"}]
        sidebar = [{"id": "browser.sidebar." + key} for key in ("url", "new-tab")]
        for name, visible in (("address-split-toggle", False), ("address-split-reveal", True), ("reveal-tab", True)):
            step = next(s for s in runner.SCENARIO if s["name"] == name)
            for rows in ([], page, page + sidebar[:1], page + sidebar[1:], page + sidebar):
                result = {}
                copy.elements = Mock(return_value=rows)
                runner.check_address_field(step, (copy,), result)
                self.assertEqual("appkit_sidebar_problem" in result, rows != (page + sidebar if visible else page))

    def test_split_has_one_set_of_window_buttons_during_sidebar_and_library_changes(self):
        copy = runner.Copy("gpui")
        for name in ("toggle", "reveal", "library", "downloads", "back"):
            step = next(s for s in runner.ADDRESS_STEPS if s["name"] == "address-split-" + name)
            for buttons in ([], [0, 1], [0, 1, 1], [0, 1, 2] * 2, [2, 0, 1]):
                rows = [{"id": "browser.window.control." + str(i)} for i in buttons]
                copy.elements = Mock(return_value=rows)
                result = {}
                runner.check_address_field(step, (copy,), result)
                self.assertEqual("gpui_window_controls_problem" in result, sorted(buttons) != [0, 1, 2])

    def test_exit_library_returns_input_to_the_same_pane(self):
        step = next(s for s in runner.ADDRESS_STEPS if s["name"] == "address-split-library-key")
        before = ["Address Blue", "Address Orange B B"]
        copies = (self.copy("appkit", before), self.copy("gpui", before))
        for copy in copies:
            self.assertIsNone(runner.act(step, copy))
            copy.keys.assert_called_once_with(["b"], post=True)
        copies[0].elements = self.copy("appkit", ["Address Blue", "Address Orange B B B"]).elements
        result = {}
        runner.check_address_field(step, copies, result)
        self.assertEqual(runner.outcome(result), "wrong keyboard focus in gpui")

    def test_sidebar_toggle_requires_a_second_key_in_the_same_pane(self):
        step = next(s for s in runner.ADDRESS_STEPS if s["name"] == "address-split-toggle-key")
        copies = (self.copy("appkit", ["Address Blue", "Address Orange B"]),
                  self.copy("gpui", ["Address Blue", "Address Orange B"]))
        for copy in copies:
            self.assertIsNone(runner.act(step, copy))
            copy.keys.assert_called_once_with(["b"], post=True)
        copies[0].elements = self.copy("appkit", ["Address Blue", "Address Orange B B"]).elements
        result = {}
        runner.check_address_field(step, copies, result)
        self.assertNotIn("appkit_page_key_problem", result)
        self.assertIn("gpui_page_key_problem", result)


if __name__ == "__main__":
    unittest.main()
