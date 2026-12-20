import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, call, patch

import smoke_test


class AgentChangesTests(unittest.TestCase):
    def setUp(self):
        self.smoke = object.__new__(smoke_test.SmokeTest)
        self.smoke.server = SimpleNamespace(url=lambda name: "http://127.0.0.1:8080/" + name)
        self.smoke.open_tab = Mock(return_value="tab")
        self.smoke.select = Mock()
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.instance = self.smoke.instance = Mock(out_dir=Path(directory.name), socket="unused")
        self.instance.cli.side_effect = self.cli
        self.document = {"url": self.smoke.server.url("agent-changes.html"), "timeOrigin": 12.5,
                         "next": self.smoke.server.url("two.html"),
                         "page": {"saved": {"title": "Smoke title"}, "deleted": True}}
        self.after = self.document
        self.instance.eval.side_effect = lambda script, tab: (
            {"name": "agent-upload.txt", "text": "smoke upload"} if "uploaded" in script else dict(self.document))
        batch = patch.object(smoke_test.subprocess, "run", return_value=SimpleNamespace(
            returncode=0, stdout='[3] click --tab tab @e9\n- button "Accept"', stderr=""))
        batch.start()
        self.addCleanup(batch.stop)
        self.accepted = False
        self.error = None

    def cli(self, command, *args):
        if command == "snapshot":
            names = ["Title", "Save", "Load results", "Delete draft", "Notify", "Choose a file",
                     "Next page", "Under the banner", "Accept"]
            roles = {"Title": "textbox", "Next page": "link"}
            return {"snapshot": "\n".join(f'- {roles.get(name, "button")} "{name}" [ref=e{index}]'
                                          for index, name in enumerate(names, 1))}
        if command == "dialog":
            self.accepted = True
        if command != "click":
            return {}
        ref = args[-1]
        if ref == "@e7" and self.error:
            self.instance.eval.side_effect = [self.after]
            if isinstance(self.error, Exception):
                raise self.error
            raise RuntimeError(self.error)
        if ref in ("@e8", "@e9", "@e1"):
            raise RuntimeError({"@e8": "covered by Cookies", "@e9": "Accept is gone from the page",
                                "@e1": "from an earlier page"}[ref])
        return {"changes": {"@e3": '+ link "Gamma" [ref=e12]',
                            "@e4": 'confirm "Delete this draft?" was ' + ("accepted" if self.accepted else "dismissed"),
                            "@e5": 'alert "Draft saved" was accepted',
                            "@e7": "url: two.html"}[ref]}

    def test_failed_click_keeps_the_batch_and_both_documents_without_retrying(self):
        self.error = "openarc click: @e7 is from an earlier page"
        self.after = dict(self.document, timeOrigin=23.5)
        with self.assertRaisesRegex(smoke_test.CheckFailed, self.error) as failure:
            self.smoke.check_agent_changes()
        steps = failure.exception.details["steps"]
        self.assertEqual(steps["before_navigation"]["timeOrigin"], 12.5)
        self.assertEqual(steps["navigation_failure"]["timeOrigin"], 23.5)
        self.assertEqual(steps["refs"]["Next page"], "@e7")
        self.assertIn("[3] click", steps["batch"])
        calls = self.instance.cli.call_args_list
        self.assertEqual(calls.count(call("snapshot", "--tab", "tab", "-i")), 1)
        self.assertEqual(calls.count(call("click", "--tab", "tab", "@e7")), 1)
        self.assertEqual(calls[-1], call("close", "tab"))

    def test_timed_out_navigation_preserves_the_original_steps_and_closes_the_tab(self):
        self.error = smoke_test.subprocess.TimeoutExpired(["openarc", "click"], 10)
        with self.assertRaisesRegex(smoke_test.CheckFailed, "timed out") as failure:
            self.smoke.check_agent_changes()
        self.assertEqual(failure.exception.details["steps"]["before_navigation"]["timeOrigin"], 12.5)
        self.assertEqual(self.instance.cli.call_args_list[-1], call("close", "tab"))

    def test_unavailable_page_does_not_hide_the_click_error(self):
        self.error = "stale link"
        self.after = RuntimeError("no page")
        with self.assertRaisesRegex(smoke_test.CheckFailed, self.error) as failure:
            self.smoke.check_agent_changes()
        self.assertEqual(failure.exception.details["steps"]["navigation_failure"], "no page")

    def test_early_navigation_is_not_a_successful_link_click(self):
        self.document["url"] = self.smoke.server.url("two.html")
        with self.assertRaisesRegex(smoke_test.CheckFailed, "before_navigation"):
            self.smoke.check_agent_changes()

    def test_navigation_still_rejects_the_old_textbox(self):
        steps = self.smoke.check_agent_changes()["steps"]
        self.assertEqual(steps["earlier"], "from an earlier page")
        self.instance.cli.assert_any_call("click", "--tab", "tab", "@e1")
