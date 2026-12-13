"""Exercise Windows check teardown without opening a window or contacting the build host."""

import json
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

import checks
import windows_check as win


class WindowsExitTests(unittest.TestCase):
    def run_check(self, *, dumps="", stderr="", stopped="stopped", closed="closing", close_exit=0, close_error=""):
        driver = win.Windows()
        with tempfile.TemporaryDirectory() as directory:
            driver.report = Path(directory)
            driver.start = lambda: None
            driver.server_run = "windows-synthetic"
            driver.launched = True
            driver.log = lambda message: None

            def run(args, **kwargs):
                if args[:2] == ["ssh", win.WIN]:
                    action = args[2].split("windows_check.ps1 ")[1].split()[0]
                    if action == "close":
                        if isinstance(closed, Exception):
                            raise closed
                        return win.subprocess.CompletedProcess(args, close_exit, closed, close_error)
                    if action == "forget-credentials":
                        return win.subprocess.CompletedProcess(args, 0, "none", "")
                    return win.subprocess.CompletedProcess(args, 0, stopped if action == "stop" else "", "")
                if args[:2] == ["ssh", win.WSL]:
                    return win.subprocess.CompletedProcess(args, 0, dumps, "")
                self.assertEqual(args[0], "scp")
                if args[-2].endswith("openarc-stderr.log"):
                    Path(args[-1]).write_text(stderr)
                return win.subprocess.CompletedProcess(args, 0)

            with patch.object(win.subprocess, "run", side_effect=run), patch.object(win.time, "sleep"), \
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

    def test_only_the_check_profiles_lose_their_synthetic_sign_ins(self):
        default = "openarc-password.runtime-parity-check:"
        first = "openarc-password.profile-50726f66696c652031.runtime-parity-check:"
        second = "openarc-password.profile-50726f66696c65203132.runtime-parity-check:"
        other = "openarc-password.profile-50726f66696c652032.runtime-parity-check:"
        # Exercise the prefix allowlist in the desktop helper without loading any Windows APIs.
        helper = (win.HERE / "windows_check.ps1").read_text()
        pattern = helper.split('Regex.IsMatch(prefix,', 1)[1].split('@"', 1)[1].split('"', 1)[0]
        allowed = re.compile(pattern.replace(r"\z", r"\Z"))
        own = {default + "https://a.test", first + "https://a.test", second + "https://a.test#user"}
        protected = {other + "https://b.test", "openarc-password:https://a.test",
                     first.replace(".runtime-parity-check", "") + "https://a.test",
                     first.replace("parity-check", "parity-check-other") + "https://a.test"}
        store = own | protected

        def forget(action, prefix):
            self.assertEqual(action, "forget-credentials")
            self.assertRegex(prefix, allowed)
            store.difference_update({key for key in store if key.startswith(prefix)})
            return "cleared"

        for invalid in ["", "openarc-password.", default[:-1], default.replace("parity-check", "*"),
                        first.replace("31.", "30."), first.replace("31.", "313a."), first + "*"]:
            self.assertNotRegex(invalid, allowed)
        names = "Profile 1\0Profile 12\0Profile 1\0Profile 02\0Profile 0\0Profile 2\n\0Profile *\0"
        with patch.object(win, "ssh", return_value=names), patch.object(win, "windows", side_effect=forget) as calls:
            win.Windows().forget_sign_ins()
        self.assertEqual(store, protected)
        self.assertEqual(calls.call_count, 3)

    def test_refuse_unknown_suffix_or_unconfirmed_credential_cleanup(self):
        with patch.object(win, "ssh", return_value="") as host, patch.object(win, "windows", return_value="failed"):
            with patch.object(win, "SUFFIX", "personal"), self.assertRaises(RuntimeError):
                win.Windows().forget_sign_ins()
            host.assert_not_called()
            with self.assertRaises(RuntimeError):
                win.Windows().forget_sign_ins()

    def test_shutdown_keeps_only_safe_diagnostics(self):
        private = r"C:\Users\test\check.ps1 --token=secret"
        for response, reason in [
            (dict(closed="", close_exit=1, close_error="unverified process in this Windows layout " + private),
             "owner-unverified, exit=1"),
            (dict(closed="the shell has no window " + private), "window-missing, exit=0"),
            (dict(closed="", close_exit=255, close_error=private), "stderr, exit=255"),
            (dict(closed=private), "unexpected-reply, exit=0"),
            (dict(closed=""), "no-reply, exit=0"),
            (dict(closed=win.subprocess.TimeoutExpired(private, 60)), "timeout"),
        ]:
            with self.subTest(reason=reason):
                code, rows = self.run_check(**response, stopped="forced=12")
                self.assertEqual(code, 1)
                self.assertEqual(rows[0]["problems"], [
                    f"could not confirm the window close request ({reason})",
                    "the shell did not exit cleanly (forced=12)",
                ])
        code, rows = self.run_check(stopped="forced=12 " + private)
        self.assertEqual(code, 1)
        self.assertEqual(rows[0]["problems"], ["the shell did not exit cleanly (unexpected-reply, exit=0)"])

    def test_previous_crash_is_kept_apart(self):
        with tempfile.TemporaryDirectory() as directory:
            driver = win.Windows()
            driver.report = Path(directory)
            driver.log = lambda message: None
            folder = f"{win.MOUNT}/{win.DATA}"
            dumps = (f"{folder}/Chrome/Crashpad/reports/previous.dmp\n"
                     f"{folder}/WebView2/EBWebView/Crashpad/reports/previous.dmp")
            with patch.object(win, "ssh", return_value=dumps), patch.object(win.subprocess, "run") as copy:
                driver.keep_crashes(previous=True)
            self.assertEqual(copy.call_args_list[0].args[0][-1], str(driver.report / "previous/crashes"))
            self.assertEqual(copy.call_args_list[1].args[0][-1], str(driver.report / "previous/webview-crashes"))
            self.assertFalse((driver.report / "crashes").exists())
            self.assertFalse((driver.report / "webview-crashes").exists())

    def test_webview_crash_rejects_an_otherwise_successful_run(self):
        dump = f"{win.MOUNT}/{win.DATA}/WebView2/EBWebView/Crashpad/reports/current.dmp"
        code, rows = self.run_check(dumps=dump)
        self.assertEqual(code, 1)
        self.assertEqual(rows[0]["problems"], ["WebView2 wrote 1 crash report(s)"])

    def test_failed_exit_rejects_the_run(self):
        for problem in ({"dumps": f"{win.MOUNT}/{win.DATA}/Chrome/Crashpad/reports/current.dmp"},
                        {"stderr": "thread 'main' panicked at src/main.rs"},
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
