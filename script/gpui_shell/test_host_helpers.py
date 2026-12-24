"""The helpers that stay on a host for a run: what they answer, and what a picture that never came does to the report."""
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

import host_shell
import linux_check as linux
import windows_check as win


class LinuxHelperTests(unittest.TestCase):
    def test_commands_are_answered_in_turn_and_a_bad_one_does_not_end_the_helper(self):
        requests = [{"run": "echo out; echo err >&2; exit 3", "timeout": 5}, {"run": "sleep 5", "timeout": 0.1},
                    {"unknown": True}, {"run": "cat", "timeout": 5}]
        replies = io.StringIO()
        host_shell.serve(io.StringIO("".join(json.dumps(request) + "\n" for request in requests)), replies)
        first, late, unknown, last = map(json.loads, replies.getvalue().splitlines())
        self.assertEqual(first, {"code": 3, "out": "out\n", "err": "err\n"})
        self.assertEqual((late["code"], late["err"]), (124, "timed out"))
        self.assertIn("KeyError", unknown["error"])
        self.assertEqual(last["code"], 0)  # It does not read the requests that follow.

    def test_a_still_screen_is_one_that_stopped_changing(self):
        clock = Mock(now=0.)
        clock.monotonic = lambda: clock.now
        clock.sleep = lambda seconds: setattr(clock, "now", clock.now + seconds)
        with patch.object(host_shell, "time", clock):
            frame, still = host_shell.settled(lambda: b"end" if clock.now > 0.5 else str(clock.now), 0.15, 2)
            self.assertEqual((frame, still), (b"end", True))
            self.assertLess(clock.now, 0.8)
            clock.now = 0.
            self.assertFalse(host_shell.settled(lambda: str(clock.now), 0.15, 1)[1])


class Pictures:
    """The pictures come in one transfer, and only those of this run."""

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.report = Path(directory.name)
        self.host = {}
        self.transfers = 0

    def transfer(self, args, input, **kwargs):
        self.transfers += 1
        for name in input.splitlines():
            if name in self.host:
                (Path(args[-1]) / name).write_bytes(self.host[name])
        return subprocess.CompletedProcess(args, 0)

    def collected(self, module, driver):
        with patch.object(module.subprocess, "run", self.transfer):
            return driver.collect()

    def check_pictures(self, module, driver, prefix=""):
        for name in ("good", "changed", "lost"):
            (self.report / f"{name}.png").write_bytes(b"previous run")
            self.host[f"{prefix}{name}.png"] = name.encode()
            driver.shot(name)
            self.assertFalse((self.report / f"{name}.png").exists())
        self.host[f"{prefix}changed.png"] = b"another run"
        del self.host[f"{prefix}lost.png"]
        self.assertEqual(set(self.collected(module, driver)), {"changed", "lost"})
        self.assertEqual((self.report / "good.png").read_bytes(), b"good")
        self.assertFalse((self.report / "changed.png").exists())
        self.assertFalse((self.report / "lost.png").exists())
        self.assertEqual(self.transfers, 1)
        self.assertEqual(self.collected(module, driver), {})


class LinuxPictureTests(Pictures, unittest.TestCase):
    def test_pictures(self):
        driver = linux.Linux.__new__(linux.Linux)
        driver.report, driver.pictures = self.report, {}
        sums = {}

        def ask(request, timeout):
            if "grab" in request:
                sums[request["grab"]] = hashlib.sha256(request["grab"].encode()).hexdigest()
                return {"still": True}
            return {"folder": "/tmp/x"} if "folder" in request else {"pictures": {n: sums[n] for n in request["pictures"]}}

        with patch.object(linux, "host", Mock(ask=ask)):
            self.check_pictures(linux, driver)


class WindowsHelperTests(Pictures, unittest.TestCase):
    def setUp(self):
        super().setUp()
        self.asked = []
        self.replies = {}
        self.driver = win.Windows()
        self.driver.report, self.driver.pictures = self.report, {}
        self.driver.log = Mock()
        helper = patch.object(win, "helper", Mock(ask=self.ask))
        helper.start()
        self.addCleanup(helper.stop)

    def ask(self, request, timeout):
        self.asked.append((request["action"], *request["arguments"]))
        reply = self.replies.get(request["action"], "")
        if isinstance(reply, Exception):
            raise reply
        return {"output": reply(*request["arguments"]) if callable(reply) else reply, "failed": False}

    def test_pictures(self):
        self.replies["settle"] = lambda still, most, path: "saved " + hashlib.sha256(
            path.split("shot-")[1][:-4].encode()).hexdigest().upper()
        self.check_pictures(win, self.driver, "shot-")

    def test_a_picture_without_a_receipt_fails_the_step(self):
        self.replies["settle"] = "moving"
        with self.assertRaises(RuntimeError):
            self.driver.shot("step")
        self.assertEqual(self.driver.collect(), {})

    def test_input_needs_its_own_receipt_and_is_never_told(self):
        for reply, failed in [("", False), ("typed private", False), ("typed", True)]:
            with patch.object(win.helper, "ask", lambda *_: {"output": reply, "failed": failed}):
                with self.assertRaises(RuntimeError) as error:
                    self.driver.type_text("private")
                self.assertNotIn("private", str(error.exception))
        self.replies["text"] = "typed"
        self.driver.type_text("private")

    def test_actions_with_windows_or_keyboards_of_their_own_start_a_process(self):
        with patch.object(win.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "ok", "")) as run:
            for action in ("start", "stop", "drag-in", "ime-compose", "emoji", "forget-credentials"):
                win.windows(action)
            self.assertEqual(run.call_count, 6)
        self.assertEqual(self.asked, [])

    def test_a_lost_helper_fails_its_action_and_the_next_one_starts_its_own(self):
        self.replies["key"] = RuntimeError("the host's helper did not answer")
        with patch.object(win.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "pressed", "")) as run:
            with self.assertRaises(RuntimeError):
                self.driver.key("Return")
            run.assert_not_called()
            self.assertIsNone(win.helper)
            self.driver.key("Return")
            run.assert_called_once()

    def test_the_desktop_scripts_actions_are_the_helpers(self):
        script = (win.HERE / "windows_check.ps1").read_text()
        for action in win.HELPED:
            self.assertIn(f'    "{action}" {{', script)

    def test_a_run_goes_on_without_a_helper(self):
        with patch.object(win, "helper", None), patch.object(win, "windows", return_value="port "):
            win.start_helper(self.driver.log)
            self.assertIsNone(win.helper)
        self.driver.log.assert_called_once()


if __name__ == "__main__":
    unittest.main()
