"""A Linux desktop report must include the frame captured for that step."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from linux_check import Linux


class LinuxCaptureTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.driver = Linux.__new__(Linux)
        self.driver.report = Path(directory.name)
        self.output = self.driver.report / "step.png"
        self.output.write_bytes(b"previous run")

    def test_failed_capture_never_reuses_a_previous_frame(self):
        for error in [subprocess.CalledProcessError(1, "ssh"), subprocess.TimeoutExpired("ssh", 60)]:
            self.output.write_bytes(b"previous run")
            with patch("linux_check.subprocess.run", side_effect=error), self.assertRaises(RuntimeError):
                self.driver.shot("step")
            self.assertFalse(self.output.exists())

    def test_incomplete_stream_never_reaches_the_report(self):
        frame = subprocess.CompletedProcess(["ssh"], 0, stdout=b"\x89PNG\r\n\x1a\ntruncated")
        with patch("linux_check.subprocess.run", return_value=frame), self.assertRaises(RuntimeError):
            self.driver.shot("step")
        self.assertFalse(self.output.exists())

    def test_current_frame_comes_directly_from_the_capture_command(self):
        png = b"\x89PNG\r\n\x1a\nbody\x00\x00\x00\x00IEND\xaeB\x60\x82"
        frame = subprocess.CompletedProcess(["ssh"], 0, stdout=png)
        with patch("linux_check.subprocess.run", return_value=frame) as capture:
            self.driver.shot("step")
            capture.assert_called_once()
            self.assertIn("import -window root png:-", capture.call_args.args[0][-1])
        self.assertEqual(self.output.read_bytes(), png)
