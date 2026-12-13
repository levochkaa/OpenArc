"""Exercise Windows check teardown without opening a window or contacting the build host."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import checks
import windows_check as win


class WindowsExitTests(unittest.TestCase):
    def run_check(self, *, dumps="", stderr="", stopped="stopped", closed="closing"):
        driver = win.Windows()
        with tempfile.TemporaryDirectory() as directory:
            driver.report = Path(directory)
            driver.start = lambda: None
            driver.server_run = "windows-synthetic"
            driver.launched = True
            driver.log = lambda message: None

            def action(name, *args):
                return {"close": closed, "stop": stopped}.get(name, "")

            def copy(args, **kwargs):
                if args[-2].endswith("openarc-stderr.log"):
                    Path(args[-1]).write_text(stderr)
                return win.subprocess.CompletedProcess(args, 0)

            with patch.object(win, "windows", side_effect=action), patch.object(win, "ssh", return_value=dumps), \
                    patch.object(win.subprocess, "run", side_effect=copy), patch.object(win.time, "sleep"), \
                    patch.object(checks, "scenario", return_value=[]), self.assertRaises(SystemExit) as exited:
                checks.run(driver, set())
            return exited.exception.code, json.loads((driver.report / "results.json").read_text())

    def test_start_failure_releases_only_the_reserved_servers(self):
        driver = win.Windows()
        driver.server_run = "windows-synthetic"
        with patch.object(driver, "servers") as servers, patch.object(driver, "stop_fixture") as stop:
            self.assertEqual(driver.stop(), [])
            self.assertEqual(driver.stop(), [])
            servers.assert_called_once_with("stop", "windows-synthetic")
            stop.assert_not_called()

    def test_normal_exit(self):
        self.assertEqual(self.run_check(), (0, []))

    def test_previous_crash_is_kept_apart(self):
        with tempfile.TemporaryDirectory() as directory:
            driver = win.Windows()
            driver.report = Path(directory)
            driver.log = lambda message: None
            with patch.object(win, "ssh", return_value="previous.dmp"), patch.object(win.subprocess, "run") as copy:
                driver.keep_crashes(previous=True)
            self.assertEqual(copy.call_args_list[0].args[0][-1], str(driver.report / "previous/crashes"))
            self.assertFalse((driver.report / "crashes").exists())

    def test_failed_exit_rejects_the_run(self):
        for problem in ({"dumps": "current.dmp"}, {"stderr": "thread 'main' panicked at src/main.rs"},
                        {"stderr": "[FATAL:layer.cc:917] Check failed: Source has different root"},
                        {"stopped": "forced=2"}, {"closed": ""}):
            with self.subTest(problem=problem):
                code, rows = self.run_check(**problem)
                self.assertEqual(code, 1)
                self.assertEqual(rows[0]["name"], "shutdown")
                self.assertFalse(rows[0]["ok"])
                self.assertTrue(rows[0]["problems"])


if __name__ == "__main__":
    unittest.main()
