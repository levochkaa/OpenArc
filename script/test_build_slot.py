#!/usr/bin/env python3
"""How `build_slot.py` lets heavy work take turns, and which simulators it may shut down."""

from __future__ import annotations

import os
import re
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT))

import build_slot  # noqa: E402

TOOL = SCRIPT / "build_slot.py"


# The tools that take every core, as a script starts them.
HEAVY = re.compile(r"(?<![\w./\"'-])(?:cargo(?: xwin)? (?:build|test|run|rustc)|xcodebuild|ninja|\./gradlew|npm run|cmake)(?= |$)|"
                   r"""["'](?:cargo|xcodebuild|ninja|\./gradlew)["'],""")
# Who starts one without naming the queue, and why that is right.
ELSEWHERE = {
    "ladybird_linux.sh": "runs on the build host",
    "release_linux.sh": "runs on the build host",
    "rust_core_linux.sh": "runs on Linux",
    "gpui_shell/parity/sync_server.sh": "runs on the build host",
    "package_graph_cache.sh": "resolves packages for build.sh",
    "rust_core_android.sh": "android.sh has the slot",
    "rust_core_credits.py": "reads Cargo's metadata",
    "test_local_release.py": "writes a stand-in for xcodebuild",
}


class Queue(unittest.TestCase):
    def test_every_script_that_compiles_on_this_mac_waits_for_a_slot(self):
        around = []
        for path in [SCRIPT.parent / "build.sh", *SCRIPT.rglob("*.sh"), *SCRIPT.rglob("*.py")]:
            name = str(path.relative_to(SCRIPT)) if SCRIPT in path.parents else path.name
            if name in ELSEWHERE or name.startswith("chromium_host/") or path == Path(__file__):
                continue
            text = path.read_text(encoding="utf-8")
            code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))
            if (found := HEAVY.search(code)) and "build_slot" not in text:
                around.append(f"{name}: {found[0]}")
        self.assertEqual(around, [], "take a slot (docs/build-slots.md), or say in ELSEWHERE why not")


class Slots(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name) / "slots"
        self.log = Path(folder.name) / "log"
        self.environment = {name: value for name, value in os.environ.items() if not name.startswith("MAC_SLOT")}
        self.environment |= {"MAC_SLOT_FOLDER": str(self.folder), "MAC_SLOT_BUILDS": "1", "LOG": str(self.log)}
        self.environment.pop("OPENARC_BUILD_SLOT", None)

    def start(self, *words: str) -> subprocess.Popen:
        process = subprocess.Popen([sys.executable, str(TOOL), *words], env=self.environment, text=True,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.addCleanup(process.communicate)
        return process

    def until(self, ready):
        limit = time.monotonic() + 20
        while not ready():
            self.assertLess(time.monotonic(), limit)
            time.sleep(0.02)

    def waiting(self) -> int:
        return len(list(self.folder.glob("build.wait.*")))

    def test_those_who_wait_go_in_the_order_they_came(self):
        first = self.start("--", "sh", "-c", 'echo first >>"$LOG"; while [ ! -e "$LOG.go" ]; do sleep 0.05; done')
        self.until(self.log.exists)
        others = []
        for number, name in enumerate(("second", "third"), 1):
            others.append(self.start("--", "sh", "-c", f'echo {name} >>"$LOG"'))
            self.until(lambda: self.waiting() == number)
        self.assertEqual(self.log.read_text(), "first\n")
        Path(f"{self.log}.go").touch()
        for process in (first, *others):
            self.assertEqual(process.wait(30), 0)
        self.assertEqual(self.log.read_text(), "first\nsecond\nthird\n")
        self.assertEqual(self.waiting(), 0)

    def test_a_command_inside_does_not_wait_and_its_status_comes_out(self):
        nested = self.start("--", sys.executable, str(TOOL), "--", "sh", "-c", "exit 7")
        self.assertEqual(nested.wait(20), 7)

    def test_the_mark_of_a_holder_that_ended_is_worth_nothing(self):
        ended = subprocess.Popen(["true"])
        ended.wait()
        marks = {f"build:{ended.pid}": False, f"build:{os.getpid()}": True, "play:1": False, "1": False}
        for mark, held in marks.items():
            with mock.patch.dict(os.environ, {build_slot.HELD: mark}):
                self.assertEqual(build_slot.inside("build"), held, mark)
            shell = subprocess.run(["bash", "-c", f'source "{SCRIPT}/build_slot.sh"; openarc_in_build_slot'],
                                   env={**self.environment, build_slot.HELD: mark})
            self.assertEqual(shell.returncode == 0, held, mark)

    def test_a_daemon_left_behind_keeps_no_slot(self):
        self.assertEqual(self.start("--", "sh", "-c", "sleep 20 >/dev/null 2>&1 &").wait(10), 0)
        self.assertEqual(self.start("--", "true").wait(10), 0)

    def test_who_died_waiting_holds_nobody_up(self):
        self.folder.mkdir()
        (self.folder / f"build.wait.{1:020}.1").write_text("gone")
        self.assertEqual(self.start("--", "true").wait(10), 0)
        self.assertEqual(self.waiting(), 0)


class Simulators(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        patch = mock.patch.object(build_slot, "FOLDER", Path(folder.name) / "slots")
        patch.start()
        self.addCleanup(patch.stop)

    def test_only_our_own_idle_ones_are_shut_down(self):
        ours = f"{build_slot.OURS}abc / iPhone 17 Pro"
        running = {"idle": ours, "used": ours, "tested": ours, "unknown": ours, "persons": "Feed / 18 Pro"}
        long_ago = time.time() - build_slot.SIM_IDLE - 1
        for udid in ("idle", "used", "tested", "persons"):
            build_slot.note_use(udid)
            if udid != "used":
                os.utime(build_slot.used(udid), (long_ago, long_ago))
        with build_slot.lock(build_slot.used("tested")), mock.patch.object(build_slot, "simctl") as simctl:
            left = build_slot.shut_down_idle(running)
        simctl.assert_called_once_with("shutdown", "idle")
        self.assertEqual(set(left), set(running) - {"idle"})

    def test_simulators_of_checkouts_that_are_gone_are_deleted(self):
        gone = build_slot.FOLDER.parent / "gone"
        for udid, owner in (("gone", str(gone)), ("here", str(SCRIPT)), ("unknown", ""), ("tested", str(gone))):
            build_slot.note_use(udid)
            build_slot.used(udid).write_text(owner)
        with build_slot.lock(build_slot.used("tested")), mock.patch.object(build_slot, "simctl") as simctl:
            build_slot.delete_orphans()
        self.assertEqual(simctl.call_args_list[-1], mock.call("delete", "gone"))
        self.assertEqual({call.args[1] for call in simctl.call_args_list}, {"gone"})
        self.assertEqual({note.name for note in build_slot.used("").glob("*")}, {"here", "unknown", "tested"})


if __name__ == "__main__":
    unittest.main()
