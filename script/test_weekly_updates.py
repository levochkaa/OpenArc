#!/usr/bin/env python3
"""Checks script/weekly_updates.py without the network or T3: when it runs, what it starts, what it leaves out."""

import argparse
import contextlib
import datetime as dt
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import weekly_updates as weekly  # noqa: E402

common = weekly.common
NIGHT = dt.datetime(2026, 12, 26, 1, 10)  # a Saturday
LADYBIRD = {"tag": "2026.52.0", "commit": "b" * 40, "base": {"commit": "a" * 40, "tag": "2026.51.1"},
            "label": "Ladybird 2026.52.0", "from": "2026.51.1"}
PI = {"version": "1.12.0", "base": "1.11.0", "label": "pi 1.12.0", "from": "1.11.0"}
GPUI = {"tag": "v1.35.0", "commit": "d" * 40, "commits": 7, "base": "c" * 40,
        "label": "GPUI of Zed v1.35.0", "from": "c" * 10}


class Weekly(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        subprocess.run(["git", "init", "--quiet", "-b", "main", str(self.root)], check=True)
        self.now = NIGHT
        self.found = {"ladybird": LADYBIRD, "pi": PI, "gpui": None}
        self.started = []
        self.messages = []
        self.thread_fails = False

        def look(name):
            def result(checkout, **options):
                if isinstance(self.found[name], Exception):
                    raise self.found[name]
                return dict(self.found[name]) if self.found[name] else None
            return result

        def start(checkout, **options):
            if self.thread_fails:
                raise RuntimeError("t3 is not running")
            self.started.append(options)
            return None if options["dry_run"] else {"threadId": "thread-1", "link": "t3://thread-1"}

        patches = [
            mock.patch.dict(os.environ, {"OPENARC_AUTOMATION_STATE_DIR": str(self.root / "state")}),
            mock.patch.object(common, "primary_checkout", return_value=self.root),
            mock.patch.object(common, "start_agent_thread", side_effect=start),
            mock.patch.object(common, "notify", side_effect=lambda text: self.messages.append(text) or True),
            mock.patch.object(weekly, "local_now", side_effect=lambda: self.now),
            mock.patch.object(weekly.gpui_watch, "prepare", return_value={"report": "applies  0001", "commit": "e" * 40}),
            *(mock.patch.object(module, "look", side_effect=look(name)) for name, module in weekly.UPDATES.items()),
        ]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)

    def tick(self):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return weekly.cmd_tick(argparse.Namespace())

    def check(self, **options):
        args = argparse.Namespace(**{"only": None, "force": False, "dry_run": False, **options})
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return weekly.cmd_check(args)

    def test_only_the_night_to_saturday_is_due(self):
        self.assertIsNone(weekly.due_night(dt.datetime(2026, 12, 25, 23, 59)))
        self.assertIsNone(weekly.due_night(dt.datetime(2026, 12, 26, 0, 59)))
        self.assertEqual(weekly.due_night(dt.datetime(2026, 12, 26, 1, 0)), "2026-12-26")
        self.assertEqual(weekly.due_night(dt.datetime(2026, 12, 26, 23, 59)), "2026-12-26")
        self.assertIsNone(weekly.due_night(dt.datetime(2026, 12, 27, 1, 0)))

    def test_one_thread_for_everything_once_a_night(self):
        self.found["gpui"] = GPUI
        self.assertEqual(self.tick(), 0)
        self.tick()
        self.assertEqual(len(self.started), 1)
        thread = self.started[0]
        self.assertEqual(thread["title"], "Weekly update: Ladybird 2026.52.0, pi 1.12.0, GPUI of Zed v1.35.0")
        self.assertEqual(thread["branch"], "tech/weekly-2026-12-26")
        self.assertIn("Ladybird, pi, GPUI: one Beta. Do the steps of each update's section in turn", thread["prompt"])
        self.assertIn("one Beta for the Mac, Windows, Linux and Android", thread["prompt"])
        self.assertIn("git cherry-pick " + "e" * 12, thread["prompt"])
        for module in weekly.UPDATES.values():
            current = module.load_state()["current"]
            self.assertTrue(current["hold"])
            self.assertEqual(current["thread"]["threadId"], "thread-1")
        self.assertEqual(len(self.messages), 1)
        self.assertIn("t3://thread-1", self.messages[0])

    def test_a_single_update_reads_as_one(self):
        self.found["ladybird"] = None
        self.tick()
        prompt = self.started[0]["prompt"]
        self.assertIn("pi: one Beta. Do the steps of its section", prompt)
        self.assertNotIn("## Ladybird", prompt)
        self.assertNotIn("## GPUI", prompt)
        self.assertNotIn("does not hold up the others", prompt)

    def test_nothing_new_ends_the_night(self):
        self.found = {"ladybird": None, "pi": None, "gpui": None}
        self.assertEqual(self.tick(), 0)
        self.assertEqual((self.started, self.messages), ([], []))
        self.assertEqual(weekly.load_state()["night"], "2026-12-26")

    def test_a_failed_look_is_tried_again_then_left_out(self):
        self.found["pi"] = OSError("offline")
        self.tick()
        self.assertEqual(self.started, [])
        self.now = NIGHT.replace(hour=4)
        self.tick()
        self.assertEqual(self.started[0]["title"], "Weekly update: Ladybird 2026.52.0")
        self.assertIn("Left out, its check or preparation failed: pi.", self.messages[0])
        self.assertNotIn("current", weekly.pi_watch.load_state())

    def test_offline_all_night_runs_later_on_saturday(self):
        found, self.found = self.found, dict.fromkeys(self.found, OSError("offline"))
        self.now = NIGHT.replace(hour=5)
        self.assertEqual(self.tick(), 1)
        self.found = found
        self.now = NIGHT.replace(hour=12)
        self.tick()
        self.assertEqual(len(self.started), 1)

    def test_a_start_that_fails_three_times_tells_the_owner_once(self):
        self.thread_fails = True
        for count in range(1, 5):
            self.assertEqual(self.tick(), 1)
            self.assertEqual(len(self.messages), 1 if count >= 3 else 0)
        self.assertNotIn("current", weekly.pi_watch.load_state())
        self.thread_fails = False
        self.tick()
        self.assertEqual(len(self.started), 1)

    def test_check_starts_the_named_updates_on_any_day(self):
        self.now = dt.datetime(2026, 12, 29, 12, 0)
        self.check(only=["pi"])
        self.assertEqual(self.started[0]["title"], "Weekly update: pi 1.12.0")
        self.assertNotIn("current", weekly.ladybird_watch.load_state())

    def test_dry_run_records_nothing(self):
        self.assertEqual(self.check(dry_run=True), 0)
        self.assertTrue(self.started[0]["dry_run"])
        self.assertEqual(weekly.load_state(), {})
        self.assertEqual(self.messages, [])

    def test_a_second_run_of_a_day_gets_a_branch_of_its_own(self):
        git = ["git", "-C", str(self.root), "-c", "user.name=test", "-c", "user.email=test@localhost"]
        subprocess.run([*git, "commit", "--quiet", "--allow-empty", "--no-gpg-sign", "-m", "base"], check=True)
        subprocess.run([*git, "branch", "tech/weekly-2026-12-26"], check=True)
        self.check()
        self.assertEqual(self.started[0]["branch"], "tech/weekly-2026-12-26-2")


if __name__ == "__main__":
    unittest.main()
