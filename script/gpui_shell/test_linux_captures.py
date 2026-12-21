"""A Linux desktop report must include the frame captured for that step."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from linux_check import Linux, ibus_engine, webview_bounds


class LinuxCaptureTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.driver = Linux.__new__(Linux)
        self.driver.report = Path(directory.name)
        self.output = self.driver.report / "step.png"
        self.output.write_bytes(b"previous run")

    def test_webview_covers_its_holder_without_scaling_twice(self):
        tree = """     0x1 "openarc": ("openarc" "Openarc")  20x20+20+20  +20+20
        0x2 (has no name): ()  1203x835+456+100  +456+144
           1 child:
           0x3 "openarc": ("openarc" "Openarc")  1204x836+0+0  +456+144
"""
        self.assertEqual(webview_bounds(tree, {3}, 2), [])
        self.assertTrue(webview_bounds(tree.replace("1204x836", "2406x1670"), {3}, 2))
        self.assertTrue(webview_bounds(tree.replace("1204x836", "1202x834"), {3}, 2))
        self.assertTrue(webview_bounds(tree.replace("1204x836", "1203x835").replace("+0+0", "+1+0"), {3}, 1))
        self.assertTrue(webview_bounds(tree, {1}, 2))
        hidden = tree.replace("0x3", "0x4").replace("1203x835", "1x1")
        self.assertEqual(webview_bounds(hidden + tree, {3}, 2), [])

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

    def test_failed_keyboard_and_pointer_input_are_reported(self):
        failure = subprocess.CompletedProcess(["ssh"], 1, stdout="", stderr="input failed")
        with patch("linux_check.subprocess.run", return_value=failure):
            with self.assertRaisesRegex(RuntimeError, "input failed"):
                self.driver.key("Escape")
            with self.assertRaisesRegex(RuntimeError, "input failed"):
                self.driver.x_click(10, 10)

    def test_no_click_at_guessed_coordinates_when_window_is_missing(self):
        with patch("linux_check.x", return_value=""):
            with self.assertRaisesRegex(RuntimeError, "window"):
                self.driver.click_page(0.5, 0.5)

    def test_ibus_switches_the_test_displays_keyboard_layout(self):
        with patch("linux_check.DISPLAY", ":199"), patch("linux_check.IBUS", "/tmp/test-ibus"):
            for engine in ("libpinyin", "xkb:us::eng"):
                cli = "DISPLAY=:199 IBUS_ADDRESS=unix:path=/tmp/test-ibus timeout 10 ibus engine"
                self.assertEqual(ibus_engine(engine), f'({cli} {engine} || test "$({cli})" = {engine})')

    def test_nonzero_ibus_exit_needs_the_requested_engine_to_be_active(self):
        # The first call switches, the second reports the actual engine.
        for reported, success in [("libpinyin", True), ("xkb:us::eng", False), ("", False)]:
            stub = 'timeout() { if [ "$#" = 4 ]; then return 1; fi; echo "$reported"; }'
            result = subprocess.run(["sh", "-c", stub + "\n" + ibus_engine("libpinyin")],
                                    env={"reported": reported})
            self.assertEqual(result.returncode == 0, success)
