"""The desktop helper must confirm a fresh frame before the report uses it."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import checks
import windows_check as win


class WindowsCaptureTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.driver = win.Windows()
        self.driver.report = Path(directory.name)
        self.driver.log = lambda message: None
        self.output = self.driver.report / "test.png"
        self.output.write_bytes(b"previous run")
        self.frame = b"this run"
        self.receipt = "saved " + hashlib.sha256(self.frame).hexdigest().upper() + "\r\n"

    def test_portrait_checks_the_inside_of_the_card_at_fractional_scale(self):
        steps = {name: (action, wanted) for name, action, wanted in win.portrait_steps(self.driver)}
        opened = steps["portrait-open"][1]
        choose = steps["portrait-black"][0]
        closed = steps["portrait-escape"][1]
        state = {"shown": "Blue"}
        with patch.object(self.driver, "command") as command, patch.object(self.driver, "click_point") as click:
            command.return_value = "1.5; 659.3333 305.33334 258.66666 248.66667 20"
            self.assertEqual(opened(state), [])
            self.assertTrue(closed(state))
            choose()
            click.assert_called_once_with(659.3333 + 238, 305.33334 + 195, 1.5)
            command.return_value = "1.5; 10 10 260 250 5"
            self.assertTrue(opened(state))
            self.assertEqual(closed(state), [])
            with self.assertRaises(RuntimeError):
                choose()

    def transfer(self, args, **kwargs):
        self.assertEqual(args[:3], ["scp", "-q", "win:C:/Users/lev/OpenArcGPUI/shot-test.png"])
        Path(args[-1]).write_bytes(self.frame)
        return subprocess.CompletedProcess(args, 0)

    def test_missing_or_obscured_window_discards_previous_capture(self):
        driver = self.driver
        for action in (lambda: driver.shot("test"), lambda: driver.system_dialog_shot("Print", "test"),
                       lambda: driver.window_shot("Settings", "test")):
            self.output.write_bytes(b"old")
            with patch.object(win, "windows", return_value="none"), patch.object(subprocess, "run") as copy:
                with self.assertRaises(RuntimeError):
                    action()
                copy.assert_not_called()
                self.assertFalse(self.output.exists())

    def test_obscured_screen_cannot_stand_in_as_window(self):
        with patch.object(win, "windows", return_value="covered") as request, patch.object(subprocess, "run") as copy:
            self.assertIsNone(self.driver.screen_picture("test"))
            self.assertEqual(request.call_count, 1)
            copy.assert_not_called()
            self.assertFalse(self.output.exists())

    def test_only_the_confirmed_frame_is_published(self):
        with patch.object(win, "windows", return_value=self.receipt), patch.object(subprocess, "run", self.transfer):
            self.driver.shot("test")
            self.assertEqual(self.output.read_bytes(), self.frame)
            self.frame = b"overwritten on host"
            with self.assertRaises(RuntimeError):
                self.driver.shot("test")
            self.assertFalse(self.output.exists())

    def test_failure_keeps_other_steps_and_shutdown(self):
        driver = self.driver
        driver.start = lambda: None
        driver.state = lambda: {"shown": "Blue"}
        with patch.object(driver, "stop", return_value=[]) as stop, patch.object(checks, "LIMIT", 0.1), \
                patch.object(win, "windows", side_effect=["none", self.receipt]), \
                patch.object(subprocess, "run", self.transfer), self.assertRaises(SystemExit) as exit_code:
            checks.run(driver, set(), lambda _: [("first", lambda: None, {}), ("test", lambda: None, {})])
        self.assertEqual(exit_code.exception.code, 1)
        stop.assert_called_once()
        rows = json.loads((driver.report / "results.json").read_text())
        self.assertEqual([row["ok"] for row in rows], [False, True])
        self.assertIn("capture", rows[0]["problems"][0])

    def test_missing_dialog_picture_is_a_failed_step_not_an_aborted_run(self):
        driver = self.driver
        driver.start = lambda: None
        driver.state = lambda: {"shown": "Blue"}
        def dialog(_):
            driver.window_shot("Settings", "missing")
            return []
        with patch.object(driver, "stop", return_value=[]), patch.object(checks, "LIMIT", 0.1), \
                patch.object(win, "windows", side_effect=lambda action, *_: self.receipt if action == "shot" else "none"), \
                patch.object(subprocess, "run", self.transfer), self.assertRaises(SystemExit):
            checks.run(driver, set(), lambda _: [("test", lambda: None, dialog)])
        rows = json.loads((driver.report / "results.json").read_text())
        self.assertFalse(rows[0]["ok"])
        self.assertIn("capture", rows[0]["problems"][0])

    def test_input_denied_cannot_be_confirmed_by_a_previous_state(self):
        for action, reply in (("real-close-titled", "none"), ("drag-in", "dropped None"),
                              ("real-move", "covered"), ("ime-compose", "no IME")):
            with self.subTest(action=action), patch.object(win, "windows", return_value=reply):
                with self.assertRaises(RuntimeError):
                    self.driver.person_input(action)
        with patch.object(self.driver, "window", return_value=(200, 300)), patch.object(win, "windows", return_value=""):
            with self.assertRaises(RuntimeError):
                self.driver.hover_page(0.3, 0.4)

    def test_input_receipts(self):
        for action, reply in (("real-close-titled", "clicked"), ("real-click", "clicked"), ("real-drag", "dragged"),
                              ("drag-in", "dropped Link"), ("drag-in", "dropped Copy"), ("real-move", "moved"),
                              ("ime-compose", "composing")):
            with self.subTest(action=action), patch.object(win, "windows", return_value=reply):
                self.driver.person_input(action)
