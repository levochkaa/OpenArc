#!/usr/bin/env python3
"""What `quick_tests.py` reads out of a test run, and which lanes a changed file asks for."""

from __future__ import annotations

import contextlib
import io
import re
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import quick_tests  # noqa: E402


def done(text: str, status: int = 0) -> subprocess.CompletedProcess:
    return subprocess.CompletedProcess(["x"], status, text)


class QuickTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.part = quick_tests.Part("linux", "shell", Path(folder.name))

    def test_counts_every_program_and_names_what_failed(self):
        quick_tests.rust_results(self.part, done(
            "test a::one ... ok\ntest a::two ... FAILED\n"
            "test result: FAILED. 1 passed; 1 failed; 0 ignored\n"
            "a::three --- FAILED\ntest result: ok. 40 passed; 0 failed; 2 ignored\n", 1))
        self.assertEqual((self.part.passed, self.part.failures), (41, ["a::two", "a::three"]))

    def test_a_program_that_crashes_is_a_failure(self):
        quick_tests.rust_results(self.part, done("test result: ok. 3 passed; 0 failed\nerror: x.exe ended with 3\n", 1))
        self.assertEqual(self.part.failures, ["error: x.exe ended with 3"])

    def test_journeys_that_fail_come_with_their_reason(self):
        quick_tests.journey_results(self.part, done(
            "ok   tabs-one  0.2 s\nFAIL tabs-two  0.4 s\n     step 3, click x: No x.\n     /tmp/two.png\n"
            "1 of 2 journeys passed in 0.5 s\n", 1))
        self.assertEqual((self.part.passed, self.part.failures), (1, ["tabs-two: step 3, click x: No x."]))

    def test_half_the_walks_are_new_unless_a_number_is_given(self):
        self.assertEqual(quick_tests.walk_options(48, None), ["--wander", "24", "--fresh", "24"])
        self.assertEqual(quick_tests.walk_options(5, None), ["--wander", "5", "--fresh", "0"])
        self.assertEqual(quick_tests.walk_options(1, 83812), ["--wander", "1", "--seed", "83812"])

    def test_a_new_walk_that_fails_says_how_to_play_it_again(self):
        quick_tests.walk_results(self.part, done(
            "new walks: 83800 to 83823\nFAIL walk-7  9.1 s\n     panicked at a.rs\n     after x: /tmp/walk-7.log\n"
            "FAIL walk-83812  8.0 s\n     no end\n46 of 48 walks passed in 60.0 s, 200 steps each\n", 1))
        self.assertEqual((self.part.passed, self.part.failures[0]), (46, "walk-7: panicked at a.rs"))
        self.assertIn("walks --walks 1 --seed 83812", self.part.failures[1])

    def test_the_hosts_tree_goes_back_while_this_mac_still_waits(self):
        returned = threading.Event()
        seen = []
        works = {"linux": lambda part: None, "mac": lambda part: seen.append(returned.wait(10))}
        with (mock.patch.object(quick_tests.Tree, "open"), mock.patch.object(quick_tests.Turn, "wait"),
              mock.patch.object(quick_tests.Tree, "close", lambda tree: returned.set()),
              mock.patch.object(quick_tests, "parts_of", lambda lane, tree, words: {"tests": works[lane]}),
              mock.patch.object(sys, "argv", ["quick_tests.py", "mac", "linux", "--out", str(self.part.log.parent)]),
              contextlib.redirect_stdout(io.StringIO())):
            self.assertEqual(quick_tests.main(), 0)
        self.assertEqual(seen, [True])

    def test_a_part_that_cannot_run_fails(self):
        def work(_):
            raise quick_tests.Failed("wsl does not answer")
        with contextlib.redirect_stdout(io.StringIO()) as shown:
            self.part.run(work)
        self.assertEqual(self.part.failures, ["wsl does not answer"])
        self.assertIn("FAIL linux", shown.getvalue())

    def test_a_changed_file_asks_for_the_lanes_it_can_break(self):
        def lanes(name: str) -> tuple[str, ...]:
            return next((lanes for pattern, lanes in quick_tests.CHANGED if re.match(pattern, name)), ())
        self.assertIn("server", lanes("Core/openarc-sync-protocol/src/lib.rs"))
        self.assertNotIn("server", lanes("Core/openarc-core/src/sidebar.rs"))
        self.assertIn("windows", lanes("script/regression/journeys/tabs-row-geometry.ui"))
        self.assertIn("walks", lanes("script/ui_journeys.py"))
        self.assertEqual(lanes("Android/ui/src/main/kotlin/A.kt"), ("android",))
        self.assertEqual(lanes("docs/chat.md"), ())
        self.assertTrue(all(set(lanes) <= set(quick_tests.LANES) for _, lanes in quick_tests.CHANGED))

    def test_a_test_program_gets_nothing_of_the_persons(self):
        environment = quick_tests.clean_environment("/tmp/home")
        self.assertEqual(environment["HOME"], "/tmp/home")
        self.assertEqual(environment["USERPROFILE"], "/tmp/home")
        self.assertFalse([name for name in environment if "KEY" in name or "TOKEN" in name])


if __name__ == "__main__":
    unittest.main()
