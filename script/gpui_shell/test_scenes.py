"""A run of a few steps brings what they need, and lanes together play every step once."""
import itertools
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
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
    driver.home, driver.data, driver.downloads_folder = "/home/test", "/home/test/data", "/home/test/downloads"
    driver.engine = engine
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
        pointer = {journeys.POINTER_STEP + name for name in journeys.names_on("windows")}
        self.assertEqual(set(left_out), ladybird | pointer)
        self.assertEqual(len(played) + len(left_out), len(steps))
        self.assertEqual(checks.chosen(steps, checks.choice(["--ladybird"]), table),
                         ({name for name, _, _ in steps} - pointer,
                          [journeys.POINTER_STEP + name for name in journeys.names_on("windows")]))
        named, _ = checks.chosen(steps, checks.choice(["ladybird-find"]), table)
        self.assertEqual(named, {"window", "ladybird-switch", "ladybird-find-page", "ladybird-find"})
        area, _ = checks.chosen(steps, checks.choice(["--area=ladybird"]), table)
        self.assertLessEqual(ladybird, area)
        self.assertFalse(checks.chosen(steps, checks.choice(["--area=tabs,settings"]), table)[0] & ladybird)

    def test_lanes_play_whole_scenes_with_what_they_need(self):
        steps = desktop(linux_check.Linux)
        table = desktop_scenes.SCENARIO
        played, _ = checks.chosen(steps, checks.choice([]), table)
        names = [name for name, _, _ in steps if name in played]
        lanes = checks.share_out(names, 4, {}, table, {"easel-new"})
        self.assertEqual(len(lanes), 4)
        self.assertEqual(set().union(*lanes), played)
        self.assertIn("easel-new", lanes[0])
        scenario = [{"name": name} for name in names]
        for lane in lanes:
            self.assertEqual(lane, [name for name in names if name in set(lane)])
            self.assertEqual(lane[0], names[0])
            for name in lane:
                self.assertLessEqual(scenes.before(name, scenario, True, table), set(lane), name)
        # Few steps play twice.
        self.assertLess(sum(map(len, lanes)), len(names) * 1.1)

    def test_a_scene_leaves_the_tabs_others_look_for(self):
        def shown_after(shown, tabs, renamed=None):
            state = {"shown": shown, "tabs": list(tabs), "favorites": ["Red"], "pinned": ["Green"],
                     "url": "https://openarcbrowser.app/releases/" if shown == "Notes" else "http://a.localhost:1/x"}

            def command(line):
                if line == "action openarc::CloseTab":
                    state["tabs"].remove(state["shown"])
                    state.update(shown=state["tabs"][-1], url="http://a.localhost:1/y")
                    return
                title = line.removeprefix("press-tab ")
                if renamed and title in renamed:
                    # The page's own title came between the look and the press.
                    state["tabs"] = [renamed.get(tab, tab) for tab in state["tabs"]]
                    renamed.clear()
                    raise RuntimeError(f"error: no tab {title}")
                state["shown"] = title
            checks.leave_kept_tab(SimpleNamespace(state=lambda: state, command=command))
            return state["shown"]

        tabs = ["Starter", "Orange", "Violet", "A Long Article"]
        for kept in ("Red", "Green", "Orange"):
            self.assertEqual(shown_after(kept, tabs), "A Long Article")
        self.assertEqual(shown_after("Permissions", [*tabs, "Permissions"]), "Permissions")
        self.assertEqual(shown_after("Red", tabs[:3]), "Red")
        self.assertEqual(shown_after("Notes", [*tabs, "Notes"]), "A Long Article")
        self.assertEqual(shown_after("Red", [*tabs[:3], "site.example"], {"site.example": "Notes"}), "Notes")

    def test_what_the_machine_has_once_is_named(self):
        for platform in (linux_check.Linux, windows_check.Windows):
            with self.subTest(platform.name):
                names = {name for name, _, _ in desktop(platform)}
                self.assertLessEqual(platform.alone_steps | platform.one_lane_steps, names)

    def test_a_crash_leaves_only_its_scene_unplayed(self):
        table = scenes.parse("a one\na two\na three\na four three")
        steps = ["one", "two", "two-next", "three", "four", "four-next"]
        rounds = []

        def play_round(driver, lanes, folder, alone):
            rounds.append(lanes)
            rows = {}
            for lane in lanes:
                dead = False
                for name in lane:
                    row = {"name": name, "ok": not dead and name != "two",
                           "problems": [checks.NOT_PLAYED + "it died"] if dead else []}
                    if name == "two":
                        dead = row["fatal"] = True
                    rows[name] = row
            return rows

        driver = SimpleNamespace(report=Path("/nonexistent"), alone_steps=frozenset({"four-next"}), one_lane_steps=frozenset(),
                                 log=lambda _: None)
        with patch.object(checks, "play_round", play_round):
            results = checks.play_lanes(driver, steps, 1, table)
        # The scene of `four-next` plays apart, once the lanes are done, with what it needs.
        self.assertEqual(rounds, [[["one", "two", "two-next", "three"]], [["one", "three"]],
                                  [["one", "three", "four", "four-next"]]])
        self.assertEqual([row["name"] for row in results if row["ok"]], ["one", "three", "four", "four-next"])
        self.assertEqual([row["name"] for row in results], steps)

    def test_failed_scenes_play_again_in_one_copy(self):
        table = scenes.parse("a one\na two\na three\na four\na five")
        steps = ["one", "two", "three", "three-next", "three-put-back", "four", "five"]
        for broken, passes, rounds_wanted in (
                # `three-next` ran out of time beside the others; `five` is broken.
                ({"three-next", "five"}, {"three-next"}, 2), (set(steps), set(), 1), (set(), set(), 1)):
            rounds = []

            def play_round(driver, lanes, folder, alone):
                rounds.append((lanes, alone))
                bad = broken if len(rounds) == 1 else broken - passes
                return {name: {"name": name, "ok": name not in bad, "problems": ["late"] if name in bad else []}
                        for lane in lanes for name in lane}

            driver = SimpleNamespace(report=Path("/nonexistent"), alone_steps=frozenset(), one_lane_steps=frozenset(),
                                     log=lambda _: None)
            with patch.object(checks, "play_round", play_round), patch.object(checks, "PLAYED_AGAIN", 0.8):
                results = {row["name"]: row for row in checks.play_lanes(driver, steps, 2, table)}
            self.assertEqual(len(rounds), rounds_wanted)
            self.assertEqual({name for name, row in results.items() if not row["ok"]}, broken - passes)
            if passes:
                self.assertEqual(rounds[1], ([["one", "three", "three-next", "three-put-back", "five"]], True))
                self.assertEqual(results["three-next"]["first_problems"], ["late"])


if __name__ == "__main__":
    unittest.main()
