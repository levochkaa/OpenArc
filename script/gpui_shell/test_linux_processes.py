"""Exercise the runner against a synthetic /proc. Never connect to a host, start apps or signal a process."""

import contextlib
import io
import re
import signal
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import linux_check as check
import linux_processes as host

CURSOR = "dbus-monitor --address unix:path=/tmp/openarc-parity-ibus"


class LinuxProcessTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.token = "parity-" + "1" * 32
        self.marker = "OPENARC_TEST_RUN=" + self.token
        self.chrome = str(host.ROOT / "linux/chrome-engine/chrome")
        self.commands = {}
        self.sent = []
        self.closed = []
        self.waiting = []
        self.stack = contextlib.ExitStack()
        self.addCleanup(self.stack.close)
        self.mock(host, "PROC", self.root)
        self.mock(host, "LOCK", self.root / "lock")
        (self.root / "net").mkdir()
        (self.root / "net/unix").write_text("")
        self.mock(host.subprocess, "run", side_effect=self.pgrep)
        self.mock(host.subprocess, "Popen", side_effect=AssertionError("unexpected process"))
        self.mock(host.socket, "socket", side_effect=AssertionError("unexpected socket"))
        self.mock(host.os, "pidfd_open", side_effect=lambda pid: pid + 1000)
        self.mock(host.os, "close", side_effect=self.closed.append)
        self.mock(host.signal, "pidfd_send_signal", side_effect=lambda fd, sig: self.sent.append((fd, sig)))
        poller = SimpleNamespace(register=lambda fd, event: self.waiting.append((fd, event)),
                                 unregister=lambda fd: None, poll=lambda timeout: self.waiting)
        self.mock(host.select, "poll", return_value=poller)
        host.LOCK.write_text(self.token)

    def mock(self, obj, name, *args, **kwargs):
        return self.stack.enter_context(patch.object(obj, name, *args, create=True, **kwargs))

    def pgrep(self, args, **kwargs):
        self.assertEqual(args[:-1], ["pgrep", "-u", str(host.os.getuid()), "-f", "--"])
        rows = [str(pid) for pid, command in self.commands.items() if re.search(args[-1], command)]
        return SimpleNamespace(stdout="\n".join(rows), returncode=0 if rows else 1)

    def process(self, pid, command, marker=None):
        self.commands[pid] = command
        proc = self.root / str(pid)
        proc.mkdir()
        (proc / "cmdline").write_bytes(command.replace(" ", "\0").encode() + b"\0")
        (proc / "environ").write_bytes(b"X=1\0" + (marker or self.marker).encode() + b"\0Y=2\0")
        return proc

    def browser(self, pid, sid, start=900, flat=True):
        proc = self.root / str(pid)
        stat = f"{pid} (chrome (helper)) S 4 {sid} {sid} " + "0 " * 15 + f"{start} 0 0\n"
        (proc / "stat").write_text(stat)
        if flat:
            (proc / "cmdline").write_bytes(self.commands[pid].encode() + b"\0")
        (proc / "environ").write_bytes(b"")

    def leader(self, pid, number=":91"):
        self.browser(pid, pid)
        host.receipt(host.LOCK.read_text()).write_text(number + "\n" + (self.root / str(pid) / "stat").read_text())

    def test_browser_restart_keeps_services_and_the_run_reservation(self):
        self.process(10, "./openarc --no-activate")
        self.leader(10)
        self.browser(10, 10, flat=False)
        self.process(11, "python3 -m http.server 47731")
        self.process(12, "./openarc --no-activate")
        self.browser(12, 12, flat=False)
        with self.mock(host.signal, "pidfd_send_signal", side_effect=lambda fd, sig: (
                self.sent.append((fd, sig)), (self.root / "10/stat").unlink())):
            host.control(self.token, "restart")
        self.assertEqual(self.sent, [(1010, signal.SIGTERM)])
        self.assertTrue(host.LOCK.exists())
        self.assertFalse(host.receipt(self.token).exists())

    def test_restart_accepts_unreaped_leader_after_pidfd_confirms_exit(self):
        proc = self.process(10, "./openarc --no-activate")
        self.leader(10)
        stat = proc / "stat"
        with self.mock(host.signal, "pidfd_send_signal", side_effect=lambda fd, sig:
                       stat.write_text(stat.read_text().replace(") S ", ") Z "))):
            host.control(self.token, "restart")
        self.assertFalse(host.receipt(self.token).exists())
        self.assertTrue(host.LOCK.exists())

    def test_restart_refuses_a_live_leader_and_never_signals_a_reused_pid(self):
        self.process(10, "./openarc --no-activate")
        self.leader(10)
        with self.assertRaisesRegex(SystemExit, "could not confirm"):
            host.control(self.token, "restart")
        self.assertTrue(host.receipt(self.token).exists())
        self.browser(10, 10, start=990)
        self.sent.clear()
        host.control(self.token, "restart")
        self.assertFalse(self.sent)
        self.assertTrue(host.LOCK.exists())

    def test_same_commands_other_runs_and_unmarked_services_survive(self):
        commands = [self.chrome + " --openarc-shell=test", "./openarc --no-activate", "python3 -m http.server 47731",
                    "python3 auth_server.py 47732", f"python3 {host.ROOT}/chat_stub.py 47758",
                    "/test/bin/oo7-daemon --login", "dbus-daemon --config-file=test", "ibus-daemon --xim",
                    CURSOR, "dbus-monitor --address unix:path=/tmp/openarc-parity-bus"]
        for pid, cmd in enumerate(commands, 10):
            self.process(pid, cmd)
            self.process(pid + 100, cmd, "OTHER=" + self.marker)
            self.process(pid + 200, cmd, self.marker + "0")
            self.process(pid + 300, cmd, "DISPLAY=:0")
        self.leader(10)
        self.browser(11, 10, flat=False)
        self.process(500, "other")
        self.process(501, self.chrome + " --type=renderer")
        self.process(502, "oo7-daemon --login").joinpath("environ").unlink()
        host.control(self.token, "stop")
        self.assertCountEqual(self.sent, [(1010 + i, signal.SIGTERM) for i in range(len(commands))])
        self.assertNotIn(1500, self.closed)
        self.assertEqual(len(self.closed), 4 * len(commands) + 2)
        self.assertFalse(host.LOCK.exists())

    def test_stop_includes_only_the_chat_worker_of_this_session(self):
        self.process(21, self.chrome + " --openarc-shell=test")
        self.leader(21)
        for pid, sid in [(22, 21), (23, 88)]:
            self.process(pid, f"{host.ROOT}/test-data/chat/ChatAgent/pi-1.8.0/pi/pi --mode rpc")
            self.browser(pid, sid, flat=False)
            child = self.process(pid + 10, f"{host.ROOT}/linux/openarc mcp")
            (child / "stat").write_text(f"{pid + 10} (mcp) S {pid} {pid + 10} {pid + 10}")
        host.control(self.token, "stop")
        self.assertCountEqual(self.sent, [(1022, signal.SIGTERM), (1032, signal.SIGTERM), (1021, signal.SIGTERM)])
        self.assertEqual(self.sent[-1][0], 1021)

    def test_web_and_cursor_have_narrower_targets(self):
        self.process(21, self.chrome + " --openarc-shell=test")
        self.leader(21)
        self.process(2, self.chrome + " --web-app-bundle=test")
        self.process(3, self.chrome + " --web-app-bundle=test", "DISPLAY=:0")
        self.process(4, self.chrome + " --arg=--web-app-bundle=test")
        self.browser(2, 21)
        self.browser(3, 99)
        self.browser(4, 21)
        self.process(8, self.chrome + " --web-app-bundle=test --type=renderer")
        self.browser(8, 21)
        self.process(5, CURSOR)
        self.process(6, CURSOR, "DISPLAY=:0")
        self.process(7, "dbus-monitor --address unix:path=/tmp/openarc-parity-bus")
        host.control(self.token, "web")
        self.assertEqual(self.sent, [(1002, signal.SIGTERM)])
        self.waiting.clear()
        host.control(self.token, "cursor")
        self.assertEqual(self.sent[-1], (1005, signal.SIGTERM))
        self.assertEqual(len(self.sent), 2)
        self.assertTrue(host.LOCK.exists())

    def test_a_lane_stops_its_own_and_leaves_the_reservation(self):
        lane = self.token + "-2"
        self.process(5, CURSOR + "-2", f"OPENARC_TEST_RUN={lane}")
        self.process(6, CURSOR, self.marker)
        self.process(7, CURSOR + "-3", f"OPENARC_TEST_RUN={self.token}-3")
        host.control(lane, "stop")
        self.assertEqual(self.sent, [(1005, signal.SIGTERM)])
        self.assertEqual(host.LOCK.read_text(), self.token)
        for stranger in ("parity-" + "2" * 32 + "-2", self.token + "-x", self.token + "2"):
            with self.subTest(stranger), self.assertRaises(SystemExit):
                host.control(stranger, "stop")

    def test_other_lock_and_failed_preflight_preserve_the_fixture(self):
        with self.assertRaises(SystemExit):
            host.control("other", "stop")
        with self.assertRaises(SystemExit):
            host.begin("other", ":91", [])
        self.assertEqual(host.LOCK.read_text(), self.token)
        host.LOCK.unlink()
        self.mock(host.socket, "socket", side_effect=OSError("port in use"))
        with self.assertRaises(OSError):
            host.begin("other", ":91", [47731])
        self.assertFalse(host.LOCK.exists())
        self.assertFalse(self.sent)

    def test_pid_reuse_never_retries_by_number(self):
        self.process(19, "oo7-daemon --login")
        send = self.mock(host.signal, "pidfd_send_signal", side_effect=ProcessLookupError())
        kill = self.mock(host.os, "kill", side_effect=AssertionError("numeric PID"))
        host.control(self.token, "stop")
        send.assert_called_once_with(1019, signal.SIGTERM)
        kill.assert_not_called()
        self.assertEqual(self.closed, [1019])

    def test_verified_persistent_display_only(self):
        server = self.process(71, "Xvfb :91 -screen 0 1600x1000x24", "DISPLAY=:91")
        (server / "exe").symlink_to("/usr/bin/Xvfb")
        with self.assertRaises(SystemExit):
            host.display(":91", True)
        (server / "environ").write_bytes(f"OPENARC_TEST_XVFB={host.ROOT}\0".encode())
        windows = self.mock(host.subprocess, "check_output", return_value=b"11\n")
        host.display(":91", True)
        host.display(":91", True)
        windows.return_value = b"11\n12\n"
        with self.assertRaises(SystemExit):
            host.display(":91", True)
        self.assertFalse(self.sent)

    def test_sandbox_accepts_flat_and_normal_arguments_in_the_verified_session(self):
        self.process(71, self.chrome + " --openarc-shell=test --user-data-dir=/test/Chrome")
        self.leader(71)
        for pid, sid, flags in [(72, 71, " --no-sandbox"), (73, 71, ""), (74, 90, " --no-sandbox"),
                                (75, 71, " --no-sandbox=1"), (76, 71, " --url=--no-sandbox")]:
            proc = self.process(pid, self.chrome + " --type=renderer" + flags)
            (proc / "status").write_text("Seccomp:\t2\n")
            self.browser(pid, sid, start=950, flat=pid != 73)
        with contextlib.redirect_stdout(io.StringIO()) as output:
            host.control(self.token, "renderers")
        self.assertEqual(output.getvalue(), "72 2 1\n73 2 0\n75 2 1\n76 2 0\n")

    def test_session_id_without_matching_start_time_is_not_ownership(self):
        self.process(71, self.chrome + " --openarc-shell=test")
        self.leader(71)
        self.process(72, self.chrome + " --web-app-bundle=/test/Web Apps/Notes")
        self.browser(72, 71, start=1000)
        self.browser(71, 71, start=999)
        host.control(self.token, "web")
        self.assertFalse(self.sent)
        host.receipt(self.token).unlink()
        host.control(self.token, "stop")
        self.assertFalse(self.sent)

    def test_driver_marks_every_launch_and_cleans_failed_start(self):
        calls = []
        self.mock(check, "ssh", side_effect=lambda cmd, **kw: calls.append(cmd) or "/home/test")
        self.mock(check, "wait", return_value=False)
        helper = self.mock(check, "Host")
        self.mock(check.subprocess, "run")
        self.mock(check.time, "sleep")
        driver = check.Linux()
        with self.assertRaisesRegex(RuntimeError, "did not answer"):
            driver.start()
        driver.stop()
        helper.return_value.close.assert_called_once_with()
        self.assertIsNone(check.host)
        self.assertIn("begin " + driver.token, calls[1])
        self.assertTrue(any("setsid -f sh -c" in call and "read -r stat < /proc/self/stat" in call for call in calls))
        self.assertIn("stop " + driver.token, calls[-1])
        self.assertEqual(sum("stop " + driver.token in call for call in calls), 1)
        for call in calls:
            self.assertNotIn("pkill", call)
            if "setsid -f" in call:
                self.assertTrue(call.startswith("export OPENARC_TEST_RUN=" + driver.token + ";"))


    def test_build_refuses_the_layout_only(self):
        with self.assertRaisesRegex(SystemExit, "still owns"):
            host.main("idle")
        host.LOCK.unlink()
        self.process(11, "openarc").joinpath("exe").symlink_to("/opt/openarc")
        host.main("idle")
        for pid, name in enumerate(["openarc", "chrome-engine/chrome", "ladybird/bin/openarc-ladybird",
                                    "openarc-plugin-host"], 20):
            exe = self.process(pid, name) / "exe"
            exe.symlink_to(host.ROOT / "linux" / name)
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, f"in use by PID {pid}"):
                host.main("idle")
            exe.unlink()
        self.assertFalse(self.sent)

    def test_smoke_never_stops_parity(self):
        with self.assertRaisesRegex(SystemExit, "not a linux-run"):
            host.main("smoke", "stop")
        self.assertEqual(host.LOCK.read_text(), self.token)
        self.assertFalse(self.sent)

    def test_smoke_capture_and_stop_require_this_run(self):
        token = "smoke-" + "2" * 32
        host.LOCK.write_text(token)
        self.mock(host, "ROOT", self.root)
        self.process(12, self.chrome, f"OPENARC_TEST_RUN={token}\0DISPLAY=:0")
        self.leader(12, ":0")
        self.process(13, "./openarc", "DISPLAY=:0")
        self.process(14, "dbus-daemon --config-file=test", "OPENARC_TEST_RUN=" + token)
        self.process(15, self.chrome, "OPENARC_TEST_RUN=smoke-other")
        with contextlib.redirect_stdout(io.StringIO()) as output:
            host.main("smoke", "shot", ":0")
        self.assertEqual(output.getvalue(), "12\n")
        self.process(16, self.chrome, f"OPENARC_TEST_RUN={token}\0DISPLAY=:0")
        self.browser(16, 16)
        with contextlib.redirect_stdout(io.StringIO()) as output:
            host.main("smoke", "shot", ":0")
        self.assertEqual(output.getvalue(), "12\n")
        self.browser(12, 12, start=901)
        with self.assertRaisesRegex(SystemExit, "no verified"):
            host.main("smoke", "shot", ":0")
        self.browser(12, 12)
        host.main("smoke", "stop")
        host.main("smoke", "stop")
        self.assertEqual([fd for fd, sig in self.sent], [1014, 1012])
        self.assertFalse(host.LOCK.exists())

    def test_linux_wrapper_guards_the_layout_and_shot(self):
        source = (Path(__file__).resolve().parent.parent / "gpui_shell.sh").read_text()
        linux = source[source.index("linux_build()"):source.index("  windows-build) windows_build ;;")]
        self.assertNotIn("pkill", linux)
        self.assertNotIn("pgrep -xo", linux)
        self.assertLess(linux.index("linux_guard idle"), linux.index("sync_sources"))
        self.assertLess(linux.index("nice cargo build"), linux.rindex("linux_guard idle"))
        self.assertLess(linux.rindex("linux_guard idle"), linux.index("mkdir -p $LINUX_DIR"))
        self.assertIn("export OPENARC_TEST_RUN=", linux)
        self.assertIn("linux_session.sh", linux)
        self.assertIn("setsid -f sh -c", linux)
        for action in ("run", "shot", "stop"):
            self.assertIn("linux_guard smoke " + action, linux)


if __name__ == "__main__":
    unittest.main()
