#!/usr/bin/env python3
"""A check's own display lasts as long as its copy: `python3 script/test_own_display.py`."""

import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import own_display


class OwnDisplayTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.app = self.folder / "copy" / "OpenArc.app"
        self.app.mkdir(parents=True)
        patch = mock.patch.object(own_display, "LOCK", self.folder / "lock")
        patch.start()
        self.addCleanup(patch.stop)

    def display(self, script: str, **options) -> own_display.OwnDisplay:
        """A display from a stand-in for the helper, which makes none on this Mac."""
        tool = self.folder / "display"
        tool.write_text(f"#!/bin/sh\n{script}\n")
        tool.chmod(0o755)
        with mock.patch.object(own_display, "build_tool", return_value=tool):
            display = own_display.OwnDisplay(self.app, log=lambda _: None, **options)
        self.addCleanup(display.close)
        return display

    def test_ends_with_the_copys_bundle(self):
        display = self.display('echo "display 1 42 0 0 1440 900"; cat >/dev/null')
        self.assertEqual(display.display_id, 42)
        self.assertIsNone(display.process.poll())
        self.app.rename(self.folder / "gone")
        display.process.wait(timeout=5)

    def test_ends_when_closed(self):
        display = self.display('echo "display 1 42 0 0 1440 900"; cat >/dev/null')
        display.close()
        self.assertIsNotNone(display.process.poll())

    def test_ends_with_the_process_that_starts_the_copy(self):
        starter = subprocess.Popen(["/bin/sleep", "60"])
        self.addCleanup(starter.wait)
        self.addCleanup(starter.kill)
        display = self.display('echo "display 1 42 0 0 1440 900"; cat >/dev/null', check=starter.pid, holder="the copy")
        self.assertIn("the copy of ", own_display.LOCK.read_text())
        with self.assertRaises(subprocess.TimeoutExpired):
            display.process.wait(timeout=1.5)
        starter.kill()
        starter.wait()
        display.process.wait(timeout=5)

    def test_a_failed_helper_says_why(self):
        with self.assertRaisesRegex(RuntimeError, "no room"):
            self.display('echo "no room" >&2; exit 1')


if __name__ == "__main__":
    unittest.main()
