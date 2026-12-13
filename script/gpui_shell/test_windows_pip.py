"""Exercise PiP evidence collection without a desktop session or network."""
import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import checks
import windows_check as win


class WindowsPipTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.driver = win.Windows()
        self.driver.report = Path(directory.name)
        self.driver.log = lambda message: None
        capture = patch.object(win, "windows", return_value="none")
        copy = patch.object(win.subprocess, "run", side_effect=self.scp)
        self.capture, self.copy = capture.start(), copy.start()
        self.addCleanup(capture.stop)
        self.addCleanup(copy.stop)
        self.payload = b"synthetic playing frame"
        self.code = 0

    def scp(self, args, **kwargs):
        self.assertEqual(args[:3], ["scp", "-q", "win:C:/Users/lev/OpenArcGPUI/shot-pip.png"])
        Path(args[-1]).write_bytes(self.payload)
        return subprocess.CompletedProcess(args, self.code)

    def receipt(self):
        self.capture.return_value = "saved " + hashlib.sha256(self.payload).hexdigest().upper() + "\r\n"

    def test_missing_window_never_fetches_a_previous_frame(self):
        output = self.driver.report / "example.png"
        for reply in ("none", "", "saved previous.png", "saved " + "a" * 64 + "\nnone"):
            with self.subTest(reply=reply):
                output.write_bytes(b"old")
                self.capture.return_value = reply
                self.assertTrue(self.driver.pip_shot("example", []))
                self.copy.assert_not_called()
                self.assertFalse(output.exists())

    def test_failed_or_mixed_transfer_does_not_publish(self):
        self.receipt()
        for code, data in ((1, self.payload), (0, b"another frame"), (0, b"")):
            with self.subTest(code=code, data=data):
                self.code, self.payload = code, data
                self.assertTrue(self.driver.pip_shot("example", []))
                self.assertEqual(list(self.driver.report.iterdir()), [])
        self.copy.side_effect = subprocess.TimeoutExpired("scp", 30)
        self.assertTrue(self.driver.pip_shot("example", []))
        self.assertEqual(list(self.driver.report.iterdir()), [])

    def test_both_manual_modes_only_capture_confirmed_video(self):
        driver = self.driver
        steps = checks.manual_pip_steps(driver, lambda url: lambda: None)
        driver.click_page = lambda *args: None
        for index, mode in ((1, "playing"), (4, "paused")):
            name, enter, check = steps[index]
            state = dict(shown=f"{mode} ready {mode}", url=f"http://{driver.site}/pip-manual.html?{mode}",
                         command_bar=False, pip_controls=[])
            driver.state = lambda: state
            driver.command = lambda key: "none" if key == "pip-frame" else "no"
            enter()
            driver.command = lambda key: "2033 1082 497 280" if key == "pip-frame" else "yes"
            self.capture.reset_mock()
            self.assertTrue(check(state))
            self.capture.assert_not_called()
            state.update(shown=f"{mode} entered {mode}", pip_controls=[f"1 {mode} attached"])
            self.payload = mode.encode()
            self.capture.return_value = "none"
            self.assertTrue(check(state))
            self.receipt()
            self.assertEqual(check(state), [])
            self.assertEqual((driver.report / f"{name}-window.png").read_bytes(), self.payload)
        self.assertEqual(self.copy.call_count, 2)
        self.assertEqual((driver.report / "pip-manual-playing-enter-window.png").read_bytes(), b"playing")

    def test_existing_controls_evidence_is_required(self):
        steps = checks.pip_controls_steps(self.driver, lambda url: lambda: None)
        self.driver.command = lambda key: "2035 1083 495 279"
        for index in (1, 2):
            self.assertTrue(steps[index][2]({"pip_controls": ["1 playing attached"]}))
        self.copy.assert_not_called()


if __name__ == "__main__":
    unittest.main()
