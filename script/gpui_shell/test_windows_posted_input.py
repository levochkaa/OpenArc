"""The shell's old state cannot prove that a click, keystroke or drag was delivered."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch, Mock

import checks
import windows_check as win


class PostedInput(unittest.TestCase):
    def test_every_posted_action_requires_its_own_receipt(self):
        driver = win.Windows()
        driver.window = lambda: (400, 200)
        for action, expected in (
            (lambda: driver.click_page(.5, .5), "clicked"),
            (lambda: driver.right_click_page(.5, .5), "right-clicked"),
            (lambda: driver.drag_point((5, 8), (7, 12), 1.5), "dragged"),
            (lambda: driver.key("ctrl+t"), "pressed"),
            (lambda: driver.type_text("private"), "typed"),
        ):
            with self.subTest(expected=expected), patch.object(subprocess, "run") as send:
                for code, reply in [(0, ""), (0, "refused"), (0, "error\n" + expected), (1, expected)]:
                    send.return_value = subprocess.CompletedProcess([], code, reply, "private")
                    with self.assertRaises(RuntimeError) as error:
                        action()
                    self.assertNotIn("private", str(error.exception))
                send.return_value = subprocess.CompletedProcess([], 0, expected + "\r\n", "")
                action()

    def test_first_refused_event_stops_the_sequence(self):
        driver = win.Windows()
        driver.window = lambda: (400, 200)
        for action, replies in [(lambda: driver.type_text("first second"), ["typed", "refused"]),
                                (lambda: driver.wheel_delta(.5, .5, 60), ["refused"]),
                                (lambda: driver.wheel_delta(.5, .5, 60), ["moved", "refused"])]:
            with self.subTest(replies=replies), patch.object(subprocess, "run") as send:
                send.side_effect = [subprocess.CompletedProcess([], 0, reply, "") for reply in replies]
                with self.assertRaises(RuntimeError):
                    action()
                self.assertEqual(send.call_count, len(replies))

    def test_existing_state_does_not_hide_failed_click(self):
        driver = win.Windows()
        driver.start = Mock()
        driver.stop = Mock(return_value=[])
        driver.shot = Mock()
        driver.log = Mock()
        driver.state = Mock(return_value={"shown": "Blue"})
        steps = [("click-blue", lambda: driver.click_point(30, 12, 1), {"shown": "Blue"})]
        with tempfile.TemporaryDirectory() as folder, patch.object(checks.time, "sleep"), \
                patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "refused", "")):
            driver.report = Path(folder)
            with self.assertRaises(SystemExit) as exit_code:
                checks.run(driver, set(), lambda _: steps)
            self.assertEqual(exit_code.exception.code, 1)
            failed = json.loads((driver.report / "results.json").read_text())[0]
            self.assertFalse(failed["ok"])
            self.assertIn("action failed", failed["problems"])
            driver.stop.assert_called_once()

    def test_transport_failure_fails_only_the_step(self):
        with patch.object(subprocess, "run", side_effect=subprocess.TimeoutExpired("private", 60)):
            with self.assertRaises(RuntimeError) as error:
                win.Windows().key("Return")
            self.assertNotIn("private", str(error.exception))
