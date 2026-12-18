"""Downloads must test one unhandled Escape on the keyboard fixture, even after History."""

import unittest
from unittest.mock import Mock, patch

import checks


class DownloadKeysTests(unittest.TestCase):
    def setUp(self):
        self.driver = Mock(site="fixture.localhost:123")
        self.keys = {"url": "http://fixture.localhost:123/engine-keys.html", "shown": "Keys"}
        self.history = {"url": "openarc://history/", "shown": "History"}
        self.open_location = Mock()
        self.steps = {name: (run, wanted) for name, run, wanted in
                      checks.standard_key_steps(self.driver, self.open_location)}
        self.open_location.reset_mock()

    def problems(self, step, state):
        wanted = self.steps[step][1]
        return wanted(state) if callable(wanted) else checks.expect(state, **wanted)

    def test_restore_must_return_to_history_and_add_a_row(self):
        self.assertFalse(self.problems("keys-ctrl-w", dict(self.keys, tabs=["Keys"])))
        step = "keys-ctrl-shift-t"
        self.assertTrue(self.problems(step, dict(self.keys, tabs=["Keys", "Other"])))
        self.assertTrue(self.problems(step, dict(self.history, tabs=["Keys"])))
        self.assertFalse(self.problems(step, dict(self.history, tabs=["Keys", "History"])))

    @patch("checks.time.sleep", return_value=None)
    def test_history_is_replaced_before_clicking_and_one_escape_is_required(self, _):
        self.driver.state.side_effect = [self.history, self.keys]
        self.steps["keys-ctrl-j"][0]()
        self.open_location.assert_called_once_with("fixture.localhost:123/engine-keys.html")
        self.open_location.return_value.assert_called_once_with()
        self.driver.page_shortcut.assert_called_once_with(0.6, 0.5, "ctrl+j")
        self.assertFalse(self.problems("keys-ctrl-j", dict(self.keys, library="Downloads")))
        self.steps["keys-ctrl-j-closed"][0]()
        self.driver.key.assert_called_once_with("Escape")
        self.driver.release_front.assert_called_once_with()
        self.assertTrue(self.problems("keys-ctrl-j-closed", dict(self.keys, library="Downloads")))
        self.assertTrue(self.problems("keys-ctrl-j-closed", dict(self.history, library=None)))
        self.assertTrue(self.problems("keys-ctrl-j-closed", self.keys))
        self.assertFalse(self.problems("keys-ctrl-j-closed", dict(self.keys, library=None)))

    @patch("checks.time.sleep", return_value=None)
    def test_filtered_run_stays_on_the_fixture(self, _):
        self.driver.state.return_value = dict(self.keys, shown="Keys kept ctrl+p")
        self.steps["keys-ctrl-j"][0]()
        self.open_location.assert_not_called()
        self.driver.page_shortcut.assert_called_once_with(0.6, 0.5, "ctrl+j")

    @patch("checks.wait", return_value=False)
    @patch("checks.time.sleep", return_value=None)
    def test_no_click_on_a_page_that_did_not_navigate(self, *_):
        self.driver.state.return_value = self.history
        with self.assertRaises(RuntimeError):
            self.steps["keys-ctrl-j"][0]()
        self.driver.page_shortcut.assert_not_called()


if __name__ == "__main__":
    unittest.main()
