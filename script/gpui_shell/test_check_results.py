"""A successful state read cannot stand in for an action that never ran."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import checks


class CheckResultsTests(unittest.TestCase):
    def run_steps(self, names, action):
        driver = Mock(engine="chrome")
        driver.state.return_value = {"shown": "Keys"}
        driver.stop.return_value = []
        steps = [("fixture", action, dict(shown="Keys"))]
        with tempfile.TemporaryDirectory() as root:
            driver.report = Path(root)
            with patch.object(checks, "scenario", return_value=steps), patch("checks.time.sleep"), \
                    self.assertRaises(SystemExit) as result:
                checks.run(driver, names)
            driver.stop.assert_called_once()
            rows = json.loads((driver.report / "results.json").read_text())
            return result.exception.code, rows

    def test_an_unknown_step_is_not_a_pass(self):
        code, rows = self.run_steps({"fixture", "typo"}, Mock())
        self.assertEqual(code, 1)
        self.assertEqual([row["name"] for row in rows if not row["ok"]], ["typo"])

    def test_a_failed_action_is_not_a_pass_when_the_page_already_matches(self):
        code, rows = self.run_steps({"fixture"}, Mock(side_effect=RuntimeError("private diagnostic")))
        self.assertEqual(code, 1)
        self.assertFalse(rows[0]["ok"])
        self.assertTrue(rows[0]["problems"])
        self.assertNotIn("private diagnostic", str(rows))

    def test_the_full_scenario_still_runs_with_no_filter(self):
        code, rows = self.run_steps(set(), Mock())
        self.assertEqual(code, 0)
        self.assertTrue(rows[0]["ok"])


class ShellUiTests(unittest.TestCase):
    def step(self, driver, name):
        return next(step[1:] for step in checks.shell_ui_steps(driver, Mock()) if step[0] == name)

    @patch("checks.time.sleep")
    def test_source_after_optional_page_actions(self, _sleep):
        from unittest.mock import call

        for extra in ([], ["Cast…"]):
            driver = Mock()
            driver.state.return_value = {"menu": ["Back", "Forward", "Reload", *extra, "Translate", "-",
                                                   "View Page Source", "Inspect"]}
            action, _ = self.step(driver, "page-menu-chosen")
            action()
            self.assertEqual(driver.key.call_args_list, [call("Up"), call("Up"), call("Return")])

    def test_close_archive_after_cancelling_the_prompt(self):
        driver = Mock()
        action, check = self.step(driver, "app-dialog-library-closed")
        driver.system_dialog.side_effect = [False, True, True, False]
        with self.assertRaisesRegex(RuntimeError, "missing Archive"):
            action()
        action()
        driver.close_system_dialog.assert_called_once_with("Archive — Default")
        driver.command.assert_not_called()
        state = {"library": None, "dialog": None}
        self.assertTrue(check(state))
        self.assertFalse(check(state))


class CheckControlTests(unittest.TestCase):
    def test_retry_while_the_windows_file_is_being_rewritten(self):
        import errno
        from io import StringIO
        from check_control import serve

        with tempfile.TemporaryDirectory() as root, patch("check_control.time.sleep"):
            replies = StringIO()
            with patch.object(Path, "read_bytes", side_effect=[OSError(errno.ENODATA, "no data"), b"1 ok\r\n"]):
                serve(Path(root) / "control", [json.dumps([1, "state", 1])], replies)
            self.assertEqual(json.loads(replies.getvalue()), "ok")

    def test_broken_pipe_does_not_interrupt_shutdown(self):
        driver = checks.Driver()
        process = driver.control_process = Mock()
        process.stdin.close.side_effect = BrokenPipeError()
        driver.close_control()
        process.wait.assert_called_once()
        process.stdout.close.assert_called_once()
        self.assertIsNone(driver.control_process)

    def test_ignore_old_answers_and_incomplete_lines(self):
        from io import StringIO
        from check_control import serve

        with tempfile.TemporaryDirectory() as root:
            control = Path(root) / "check-control.txt"
            answers = control.with_suffix(".out")
            answers.write_bytes(b"1 old\n2 par\xe2")
            replies = StringIO()
            with patch("check_control.time.sleep", side_effect=lambda _: answers.write_text("1 old\nmore\n2 page ✓\n")):
                serve(control, [json.dumps([2, "state", 1]), json.dumps([3, "state", 0])], replies)
            self.assertEqual(control.read_text(), "state\nstate\n")
            self.assertEqual([json.loads(line) for line in replies.getvalue().splitlines()], ["page ✓", None])
