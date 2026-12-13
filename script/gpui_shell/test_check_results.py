"""A successful state read cannot stand in for an action that never ran."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import checks


class CheckResultsTests(unittest.TestCase):
    def run_steps(self, names, action):
        driver = Mock(engine="chrome")
        driver.state.return_value = {"shown": "Keys"}
        driver.stop.return_value = []
        steps = [("fixture", action, dict(shown="Keys"))]
        with tempfile.TemporaryDirectory() as root:
            driver.report = Path(root)
            with patch.object(checks, "scenario", return_value=steps), patch("checks.time.sleep"), \
                    self.assertRaises(SystemExit) as result:
                checks.run(driver, names)
            driver.stop.assert_called_once()
            rows = json.loads((driver.report / "results.json").read_text())
            return result.exception.code, rows

    def test_an_unknown_step_is_not_a_pass(self):
        code, rows = self.run_steps({"fixture", "typo"}, Mock())
        self.assertEqual(code, 1)
        self.assertEqual([row["name"] for row in rows if not row["ok"]], ["typo"])

    def test_a_failed_action_is_not_a_pass_when_the_page_already_matches(self):
        code, rows = self.run_steps({"fixture"}, Mock(side_effect=RuntimeError("private diagnostic")))
        self.assertEqual(code, 1)
        self.assertFalse(rows[0]["ok"])
        self.assertTrue(rows[0]["problems"])
        self.assertNotIn("private diagnostic", str(rows))

    def test_the_full_scenario_still_runs_with_no_filter(self):
        code, rows = self.run_steps(set(), Mock())
        self.assertEqual(code, 0)
        self.assertTrue(rows[0]["ok"])
