"""The motion recorder must measure the same binaries from launch to shutdown."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import parity as runner


class MacStagingTests(unittest.TestCase):
    def test_pip_return_uses_window_state_independently_of_pixel_noise(self):
        result = {"name": "pip-back", "gpui_pip": None, "differs": 0.0002}
        self.assertEqual(runner.outcome(result), "video window as expected")
        result["gpui_problem"] = "button not found"
        self.assertIn("not as expected", runner.outcome(result))

    def test_binary_changes_are_detected_even_if_the_filename_is_unchanged(self):
        with tempfile.TemporaryDirectory() as tmp:
            contents = Path(tmp) / "Contents"
            for name in ("MacOS/OpenArc", "Frameworks/" + runner.LIBRARY):
                path = contents / name
                path.parent.mkdir(parents=True)
                path.write_bytes(b"first")
            with patch.object(runner, "bundle_uuids", return_value={name: {"arm64": "abc"}}):
                first = runner.bundle_hashes(Path(tmp))
                self.assertEqual(first, runner.bundle_hashes(Path(tmp)))
                path.write_bytes(b"other")
                self.assertNotEqual(first, runner.bundle_hashes(Path(tmp)))

    def test_bundled_run_cannot_silently_use_a_debug_replacement(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(runner, "WORK", Path(tmp)):
            with self.assertRaisesRegex(RuntimeError, "prepare"):
                runner.check_bundled_shell({"gpui": {}})
            (Path(tmp) / "bundled-shell.json").write_text('{"gpui":{"shell":"old"}}')
            runner.check_bundled_shell({"gpui": {"shell": "old"}})
            with self.assertRaisesRegex(RuntimeError, "prepare"):
                runner.check_bundled_shell({"gpui": {"shell": "new"}})
