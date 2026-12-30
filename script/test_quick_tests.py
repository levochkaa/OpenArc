#!/usr/bin/env python3
"""What `quick_tests.py` reads out of a test run, and which lanes a changed file asks for."""

from __future__ import annotations

import contextlib
import io
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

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
