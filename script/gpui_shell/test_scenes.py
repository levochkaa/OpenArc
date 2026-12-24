"""A run of a few steps brings what they need, and lanes together play every step once."""
import itertools
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import checks
import desktop_scenes
import journeys
import linux_check
import parity
import scenes
import windows_check


def desktop(platform, engine="chrome"):
    driver = platform.__new__(platform)
    driver.home, driver.downloads_folder, driver.engine = "/home/test", "/home/test/downloads", engine
    driver.moves_windows = driver.closes_windows = lambda: True
    driver.command, driver.state = lambda *_, **__: "", dict
    with patch.object(platform, "ladybird", True):
        return (checks.webview_scenario if engine == "webkit" else checks.scenario)(driver)


class ScenesTests(unittest.TestCase):
    def names(self, steps):
        return [step["name"] for step in steps]

    def test_every_scene_names_steps_of_the_scenario(self):
        order = {step["name"]: index for index, step in enumerate(parity.SCENARIO)}
        self.assertEqual(len(order), len(parity.SCENARIO))
        self.assertLessEqual(set(scenes.SCENES), set(order))
        for name, (_, needs) in scenes.SCENES.items():
            for need in needs:
                self.assertLess(order[need], order[name], f"{name} needs {need}")

    def test_a_named_step_brings_its_scene_and_what_that_needs(self):
        table = scenes.parse("tabs first\ntabs open\npages closed open\nlone other")
        scenario = [{"name": name} for name in ("first", "open", "opened", "closed", "last", "other")]
        self.assertEqual(self.names(scenes.select(scenario, ["last"], [], table=table)),
                         ["first", "open", "closed", "last"])
        self.assertEqual(self.names(scenes.select(scenario, [], ["pages"], table=table)),
                         ["first", "open", "closed", "last"])
        self.assertEqual(self.names(scenes.select(scenario, [], [], table=table)), self.names(scenario))
        for wrong in ({"names": ["typo"], "areas": []}, {"names": [], "areas": ["typo"]}):
            with self.assertRaises(SystemExit):
                scenes.select(scenario, **wrong, table=table)

    def test_lanes_split_only_where_the_fixture_starts_over(self):
        scenario = [{"name": "a"}, {"name": "b"}, {"name": "c", "seeded_profile": True}, {"name": "d"},
                    {"name": "e", "seeded_profile": True}]
        seconds = {"a": 1, "b": 1, "c": 20, "d": 20, "e": 2}
        split = [self.names(chain) for chain in scenes.by_length(scenes.chains(scenario), seconds)]
        self.assertEqual(split, [["c", "d"], ["a", "b"], ["e"]])

    def test_lanes_take_every_chain_once(self):
        whole = scenes.select(parity.SCENARIO, [], [])
        with tempfile.TemporaryDirectory() as folder:
            chains = parity.Chains(Path(folder))
            chains.write(scenes.by_length(scenes.chains(whole), {}))
            taken = []
            for lane in itertools.cycle((1, 2, 3)):
                with patch.object(parity, "LANE", lane):
                    chain = chains.take()
                if not chain:
                    break
                taken += self.names(chain)
            self.assertEqual(sorted(taken), sorted(self.names(whole)))
            self.assertEqual(parity.not_taken(chains, []), [])

    def test_a_chain_no_lane_took_is_a_failure(self):
        with tempfile.TemporaryDirectory() as folder:
            chains = parity.Chains(Path(folder))
            chains.write([[{"name": "window"}]])
            self.assertTrue(parity.troubled(parity.not_taken(chains, [])[0]))
            stopped = [{"name": "find", "skipped": parity.CLIPBOARD_STOP}]
            self.assertEqual(parity.not_taken(chains, stopped), [{"name": "window", "skipped": parity.CLIPBOARD_STOP}])


class DesktopScenesTests(unittest.TestCase):
    def test_every_scene_starts_at_a_step(self):
        for engine, table in (("chrome", desktop_scenes.SCENARIO), ("webkit", desktop_scenes.WEB_VIEW)):
            names = set()
            for platform in (linux_check.Linux, windows_check.Windows):
                steps = [name for name, _, _ in desktop(platform, engine)]
                self.assertEqual(len(steps), len(set(steps)))
                order = {name: index for index, name in enumerate(steps)}
                for first, (_, needs) in table.items():
                    for need in needs:
                        if first in order:
                            self.assertLess(order[need], order[first], f"{first} needs {need}")
                names |= set(steps)
            # The side panel's step loads another extension, so it is in the scenario only when named.
            self.assertEqual(set(table) - names, {"side-panel"} & set(table))

    def test_ladybird_plays_only_when_asked(self):
        steps = desktop(windows_check.Windows)
        ladybird = {name for name, _, _ in steps if name.startswith("ladybird-")}
        self.assertGreater(len(ladybird), 40)
        table = desktop_scenes.SCENARIO
        played, left_out = checks.chosen(steps, checks.choice([]), table)
        self.assertFalse(played & ladybird)
        pointer = set(journeys.names(journeys.POINTER_STEP))
        self.assertEqual(set(left_out), ladybird | pointer)
        self.assertEqual(len(played) + len(left_out), len(steps))
        self.assertEqual(checks.chosen(steps, checks.choice(["--ladybird"]), table),
                         ({name for name, _, _ in steps} - pointer, journeys.names(journeys.POINTER_STEP)))
        named, _ = checks.chosen(steps, checks.choice(["ladybird-find"]), table)
        self.assertEqual(named, {"window", "ladybird-switch", "ladybird-find-page", "ladybird-find"})
        area, _ = checks.chosen(steps, checks.choice(["--area=ladybird"]), table)
        self.assertLessEqual(ladybird, area)
        self.assertFalse(checks.chosen(steps, checks.choice(["--area=tabs,settings"]), table)[0] & ladybird)


if __name__ == "__main__":
    unittest.main()
