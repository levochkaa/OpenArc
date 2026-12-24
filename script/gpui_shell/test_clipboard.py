#!/usr/bin/env python3
"""Whose change of the person's clipboard stopped a parity run."""

import argparse
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import parity

FIRST, SECOND, THIRD = "window", "find", "find-closed"


class ClipboardTest(unittest.TestCase):
    def settle(self, results, *runs):
        """The run's results once its suspects and what it left played again, as `runs` say, and what was played."""
        asked = []

        def play(steps, options, few_apart=False):
            asked.append([step["name"] for step in steps])
            return runs[len(asked) - 1]

        with tempfile.TemporaryDirectory() as folder, mock.patch.object(parity, "play_lanes", play), \
                mock.patch.object(parity.scenes, "select", lambda _, names, *rest: [{"name": name} for name in names]):
            options = argparse.Namespace(out=Path(folder), accept=False, pointer=False)
            return {result["name"]: result for result in parity.settle_clipboard(results, options)}, asked

    def stopped(self):
        return [{"name": FIRST, "clipboard_changed": "1 -> 2"}, {"name": SECOND, "clipboard_changed": "2 -> 3"},
                {"name": THIRD, "skipped": parity.CLIPBOARD_STOP}]

    def test_run_without_a_change_plays_nothing_again(self):
        self.assertEqual(self.settle([{"name": FIRST}])[1], [])

    def test_the_rest_plays_once_someone_else_copied(self):
        results, asked = self.settle(self.stopped(), [{"name": FIRST}, {"name": SECOND}], [{"name": THIRD}])
        self.assertEqual(asked, [[SECOND, FIRST], [THIRD]])
        self.assertFalse(any(parity.troubled(result) or "skipped" in result for result in results.values()))

    def test_a_step_that_changes_it_each_time_fails_and_the_rest_stays_unplayed(self):
        results, asked = self.settle(self.stopped(), [{"name": FIRST}, {"name": SECOND, "clipboard_changed": "3 -> 4"}])
        self.assertEqual(len(asked), 1)
        self.assertEqual([name for name, result in results.items() if parity.troubled(result)], [SECOND, THIRD])

    def test_a_change_by_the_person_is_no_suspicion(self):
        change = "1 -> 2; someone used the Mac, it may be theirs"
        self.assertEqual(self.settle([{"name": FIRST, "clipboard_changed": change}])[1], [])

    def test_a_failure_the_screens_slid_under_plays_again(self):
        first = [{"name": FIRST, "gpui_problem": "moved", "differs": 1.0, "slides": 1},
                 {"name": SECOND, "gpui_problem": "no such row", "differs": 1.0}, {"name": THIRD, "slides": 1}]
        with tempfile.TemporaryDirectory() as folder, \
                mock.patch.object(parity, "play_lanes", return_value=[{"name": FIRST, "differs": 0.0}]) as again:
            options = argparse.Namespace(out=Path(folder), accept=False, pointer=False)
            results = {result["name"]: result for result in parity.play_slid(first, options)}
        self.assertEqual([step["name"] for step in again.call_args[0][0]], [FIRST])
        self.assertEqual([name for name, result in results.items() if parity.troubled(result)], [SECOND])
        self.assertIn("played again", parity.outcome(results[FIRST]))


if __name__ == "__main__":
    unittest.main()
