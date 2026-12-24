"""A step passes on what its own action brought about, and only on a state that outlasts its picture."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import checks


class Clock:
    """The time a step sees: only its own waiting moves it."""

    def __init__(self):
        self.now = 100.

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class Shell(checks.Driver):
    """A window that shows each title from its time on, counted from the step's action."""
    name = "test"

    def __init__(self, clock, *shown, picture=0.):
        self.clock, self.shown, self.picture = clock, list(shown), picture
        self.acted = None
        self.pictures = []
        self.missing = {}

    def act(self):
        self.acted = self.clock.now

    def state(self):
        since = -1 if self.acted is None else self.clock.now - self.acted
        return {"shown": [title for at, title in self.shown if at <= since][-1]}

    def shot(self, name):
        self.clock.sleep(self.picture)
        self.pictures.append(self.state()["shown"])

    def collect(self):
        return self.missing

    def start(self):
        pass

    def stop(self):
        return []

    def log(self, message):
        pass


class StepTests(unittest.TestCase):
    def play(self, *shown, action=None, wanted=None, **shell):
        self.clock = Clock()
        self.shell = Shell(self.clock, *shown, **shell)
        with patch.object(checks, "time", self.clock):
            return checks.play(self.shell, "step", action or self.shell.act, wanted or {"shown": "Blue"})

    def test_a_wanted_change_ends_the_step_at_once(self):
        row = self.play((-1, "Green"), (0.3, "Blue"))
        self.assertTrue(row["ok"])
        self.assertLess(row["seconds"], 0.5)
        self.assertEqual(self.shell.pictures, ["Blue"])

    def test_a_state_from_before_the_action_does_not_pass_at_once(self):
        # The action's effect takes the wanted state away a moment later: looking at once would have missed it.
        row = self.play((-1, "Blue"), (0.5, "Green"))
        self.assertFalse(row["ok"])
        self.assertGreaterEqual(row["seconds"], checks.LIMIT)
        # Without an effect the state counts once it has been quiet.
        row = self.play((-1, "Blue"))
        self.assertTrue(row["ok"])
        self.assertGreaterEqual(row["seconds"], checks.QUIET)
        self.assertLess(row["seconds"], checks.QUIET + 0.5)

    def test_a_state_on_its_way_to_another_does_not_pass(self):
        row = self.play((-1, "Green"), (0.2, "Blue"), (0.4, "Red"), picture=0.5)
        self.assertFalse(row["ok"])
        self.assertIn("Red", str(row["problems"]))

    def test_the_picture_is_taken_again_after_a_change_the_step_allows(self):
        row = self.play((-1, "Green"), (0.2, "Blue"), (0.4, "Green"), (1, "Blue"), picture=0.5)
        self.assertTrue(row["ok"])
        self.assertEqual(self.shell.pictures[-1], "Blue")

    def test_a_failed_step_keeps_a_picture_of_the_failure(self):
        row = self.play((-1, "Green"), (0.3, "Red"))
        self.assertFalse(row["ok"])
        self.assertEqual(self.shell.pictures, ["Red"])

    def test_a_refused_action_fails_without_the_long_wait(self):
        def refuse():
            raise RuntimeError("refused")

        row = self.play((-1, "Blue"), action=refuse)
        self.assertEqual(row["problems"], ["action failed"])
        self.assertLess(row["seconds"], checks.FAILED_LIMIT + 0.5)
        self.assertEqual(self.shell.pictures, ["Blue"])

    def test_a_check_that_cannot_look_fails_the_step(self):
        def check(state):
            raise RuntimeError("no answer")

        self.assertEqual(self.play((-1, "Blue"), wanted=check)["problems"], ["check failed: no answer"])

    def test_a_shell_that_is_gone_ends_the_run(self):
        clock = Clock()
        shell = Shell(clock, (-1, "Blue"))
        steps = [("first", lambda: None, {"shown": "Blue"}),
                 ("crash", lambda: setattr(shell, "state", dict), {"shown": lambda title: title.startswith("Blue")}),
                 ("never", lambda: self.fail("played on"), {})]
        shell.shot = lambda name: None
        with tempfile.TemporaryDirectory() as folder, patch.object(checks, "time", clock):
            shell.report = Path(folder)
            with self.assertRaises(SystemExit) as code:
                checks.run(shell, set(), lambda _: steps)
            rows = json.loads((shell.report / "results.json").read_text())
        self.assertEqual(code.exception.code, 1)
        self.assertEqual([(row["name"], row["ok"]) for row in rows],
                         [("first", True), ("crash", False), ("never", False)])
        self.assertEqual(rows[1]["problems"], ["the shell does not answer"])
        self.assertIn("at crash", rows[2]["problems"][0])

    def test_a_press_the_shell_refused_is_not_taken_for_done(self):
        shell = checks.Driver()
        shell.control_process = Mock(poll=lambda: None)
        with patch.object(checks.select, "select", return_value=([1], [], [])):
            shell.control_process.stdout.readline.return_value = '"error: permission allow does not show"\n'
            with self.assertRaisesRegex(RuntimeError, "does not show"):
                shell.command("permission allow")
            # Other commands' answers are for the step to read.
            self.assertTrue(shell.command("anchor browser.none").startswith("error:"))

    def test_a_picture_lost_on_the_way_fails_its_step(self):
        clock = Clock()
        shell = Shell(clock, (-1, "Green"), (0.1, "Blue"))
        shell.missing = {"first": "picture transfer failed"}
        steps = [("first", shell.act, {"shown": "Blue"}), ("second", lambda: None, {"shown": "Blue"})]
        with tempfile.TemporaryDirectory() as folder, patch.object(checks, "time", clock):
            shell.report = Path(folder)
            with self.assertRaises(SystemExit) as code:
                checks.run(shell, set(), lambda _: steps)
            rows = json.loads((shell.report / "results.json").read_text())
        self.assertEqual(code.exception.code, 1)
        self.assertEqual([(row["name"], row["ok"]) for row in rows], [("first", False), ("second", True)])
        self.assertEqual(set(rows[0]["phases"]), {"action", "wait", "capture"})


if __name__ == "__main__":
    unittest.main()
