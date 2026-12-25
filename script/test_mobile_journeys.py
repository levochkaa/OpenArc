"""How `mobile_journeys.py` writes a journey's commands and reads their answers, and where the plan looks for them."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent
sys.path[:0] = [str(SCRIPT), str(SCRIPT / "regression")]

import mobile_journeys  # noqa: E402
import validate  # noqa: E402


class Journeys(unittest.TestCase):
    def test_the_site_is_put_in_and_the_end_asks_for_names(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "a.ui"
            path.write_text("open {site}/red.html\nwait --url {host}/red", encoding="utf-8")
            self.assertEqual(mobile_journeys.commands(path, "http://127.0.0.1:80"),
                             "open http://127.0.0.1:80/red.html\nwait --url 127.0.0.1:80/red\ncoverage\n")

    def test_the_first_step_that_failed_is_told(self):
        passed = {"line": "click a.b", "result": {"changes": ""}}
        self.assertIsNone(mobile_journeys.problem_of([passed, {"line": "coverage", "result": {"unnamed": 0}}]))
        self.assertEqual(
            mobile_journeys.problem_of([passed, {"line": "click c", "error": "Gone."}, {"line": "d", "skipped": True}]),
            "step 2, click c: Gone.")
        unnamed = {"line": "coverage", "result": {"unnamed": 1, "list": ["button at 1,2"]}}
        self.assertEqual(mobile_journeys.problem_of([unnamed]), "step 1, coverage: no name: button at 1,2")
        self.assertEqual(mobile_journeys.problem_of({"error": "x"}), "no steps: {'error': 'x'}")

    def test_the_plan_takes_a_phones_file_for_a_phone_only(self):
        plan = json.loads((validate.HERE / "journeys.json").read_text(encoding="utf-8"))
        journey = next(one for one in plan["journeys"] if one["id"] == "ios-settings-opens-pushes-and-closes")
        names = validate.CheckNames(validate.ROOT)
        self.assertEqual(validate.check_journey(journey, names), [])
        journey["exercised_by"]["android"] = [f"{validate.UI_JOURNEYS}/{journey['id']}.ui"]
        self.assertIn("plays another journey", validate.check_journey(journey, None)[0])


if __name__ == "__main__":
    unittest.main()
