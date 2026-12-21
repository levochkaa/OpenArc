import unittest
from types import SimpleNamespace
from unittest.mock import Mock, call, patch

import smoke_test


class SmokeHistoryTests(unittest.TestCase):
    def setUp(self):
        self.smoke = object.__new__(smoke_test.SmokeTest)
        self.smoke.options = SimpleNamespace(engine="webkit", only=["history"])
        self.smoke.tabs = {}
        prefix = "http://127.0.0.1:8080/"
        self.smoke.server = SimpleNamespace(port=8080, url=lambda name: prefix + name)
        self.start = prefix + "index.html"
        self.second = prefix + "two.html"
        self.history = []

        def cli(command, *args, **kwargs):
            if command == "history":
                return self.history
            self.history.append({"url": args[-1], "title": "Smoke One" if args[-1] == self.start else "Smoke Two"})
            return {"tab": "fixture"}

        self.smoke.instance = Mock()
        self.smoke.instance.cli.side_effect = cli
        poll = patch.object(smoke_test, "wait_until", lambda read, *_: read())
        poll.start()
        self.addCleanup(poll.stop)

    def test_title_changes_do_not_inflate_visits(self):
        url = self.second + "?history-title"
        for count in (1, 2):
            with self.subTest(visits=count):
                self.smoke.instance.cli.side_effect = [
                    {"tab": "dynamic"},
                    [{"url": url, "title": "Smoke Two", "visits": 1}],
                    [{"url": url, "title": "Reading", "visits": 1}],
                    [{"url": url, "title": "Finished", "visits": count}],
                    {},
                ]
                if count == 1:
                    self.smoke.check_history_title()
                else:
                    with self.assertRaises(smoke_test.CheckFailed):
                        self.smoke.check_history_title()
                self.smoke.instance.cli.assert_called_with("close", "dynamic")

    def test_history_alone_visits_both_pages_in_one_tab(self):
        self.smoke.check_history()
        self.assertEqual(self.smoke.instance.cli.call_args_list, [
            call("open", self.start, timeout=60),
            call("navigate", "--tab", "fixture", self.second),
            call("history", "--limit", "100"),
        ])

    def test_reuse_start_tab_from_engine_version(self):
        self.smoke.options.only.append("engine-version")
        self.smoke.tabs["start"] = "existing"
        self.history.append({"url": self.start, "title": "Smoke One"})
        self.smoke.check_history()
        self.assertEqual(self.smoke.instance.cli.call_args_list[0],
                         call("navigate", "--tab", "existing", self.second))

    def test_a_new_title_on_the_previous_address_fails(self):
        self.smoke.options.only.append("page-load-js-navigation")
        self.history.extend({"url": url, "title": "Smoke Two"} for url in (self.start, self.second))
        with self.assertRaises(smoke_test.CheckFailed):
            self.smoke.check_history()

    def test_full_and_navigation_runs_do_not_repair_missing_history(self):
        self.history.append({"url": self.start, "title": "Smoke One"})
        for only in (None, ["page-load-js-navigation", "history"]):
            with self.subTest(only=only):
                self.smoke.options.only = only
                self.smoke.instance.cli.reset_mock()
                with self.assertRaises(smoke_test.CheckFailed):
                    self.smoke.check_history()
                self.smoke.instance.cli.assert_called_once_with("history", "--limit", "100")
