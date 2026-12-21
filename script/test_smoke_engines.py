import mmap
import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import smoke_test


class CrashReportTests(unittest.TestCase):
    def test_late_write_does_not_blame_the_next_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            app = directory / "OpenArcSmoke.app"
            for name, capture in (("previous", "1970-01-01 03:59:59.9999 +0400"),
                                  ("current", "1970-01-01 04:00:01.0010 +0400"),
                                  ("unknown", "unknown")):
                (directory / f"{name}.ips").write_text(
                    f'  "captureTime" : "{capture}",\n  "procPath" : "{app}/Contents/Helpers/Renderer"')
            with patch.object(smoke_test, "CRASH_DIRS", [directory]):
                reports = smoke_test.new_crash_reports(0, app)
            self.assertCountEqual([Path(report).stem for report in reports], ["current", "unknown"])


@unittest.skipUnless(sys.platform == "darwin", "uses macOS lsof text mappings")
class SmokeEngineTests(unittest.TestCase):
    def test_only_a_mapped_engine_counts_as_loaded(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = SimpleNamespace(pid=os.getpid())
        with tempfile.TemporaryDirectory() as tmp:
            version = Path(tmp) / smoke_test.CHROME_ENGINE_FRAMEWORK / "Versions" / "160.0"
            version.mkdir(parents=True)
            fd = os.open(version, os.O_RDONLY)
            try:
                self.assertNotIn("OpenArc Framework", smoke.mapped_engines())
            finally:
                os.close(fd)

            binary = version / "OpenArc Framework"
            binary.write_bytes(b"test")
            with binary.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as mapping:
                self.assertEqual(mapping[:], b"test")
                self.assertIn("OpenArc Framework", smoke.mapped_engines())


class LaunchNotificationTests(unittest.TestCase):
    def check_launch(self, engine, permission, requests=()):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.options = SimpleNamespace(engine=engine)
        smoke.server = Mock()
        smoke.start_tab = Mock(return_value="start")
        smoke.instance = SimpleNamespace(started_at=0, eval=Mock(side_effect=[permission, "prompt"]))
        smoke.banners = SimpleNamespace(since=Mock(return_value=[]), samples=10, errors=[])
        smoke.system_log = Mock()
        smoke.system_log.requests.return_value = requests
        return smoke.check_notifications_at_launch()

    def test_only_webkit_can_deny_notifications_without_asking(self):
        self.assertEqual(self.check_launch("webkit", "denied")["permission"], "denied")
        for engine in ("chrome", "ladybird"):
            with self.assertRaisesRegex(smoke_test.CheckFailed, "Notification.permission"):
                self.check_launch(engine, "denied")

    def test_webkit_still_fails_on_a_system_request(self):
        request = {"process": "OpenArc", "message": "Requesting authorization"}
        with self.assertRaisesRegex(smoke_test.CheckFailed, "asked macOS"):
            self.check_launch("webkit", "denied", [request])

    def test_launch_without_a_followup_does_not_claim_a_saved_decision(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        launch = {"name": "no-notification-request-at-launch", "status": "pass", "evidence": "quiet"}
        smoke.results = [launch]
        smoke.qualify_launch_notification_check()
        self.assertEqual(launch["status"], "warn")
        self.assertIn("did not run", launch["evidence"])
        self.assertNotIn("already had", launch["evidence"])

    def test_later_prompt_is_positive_evidence(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        launch = {"name": "no-notification-request-at-launch", "status": "pass", "evidence": "quiet"}
        smoke.results = [launch, {"name": "notification-after-site-permission", "status": "pass", "details": {
            "requests_after_allow": [{"message": "Sending request for permission"}]}}]
        smoke.qualify_launch_notification_check()
        self.assertEqual(launch["status"], "pass")
        self.assertIn("conclusive", launch["evidence"])


class EngineIsolationTests(unittest.TestCase):
    def test_webkit_opens_a_document_before_inspecting_processes(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.options = SimpleNamespace(engine="webkit")
        smoke.instance = SimpleNamespace(app=Path("Test.app"))
        smoke.start_tab = Mock(return_value="start")
        smoke.check_no_chromium = Mock(side_effect=lambda _: smoke.start_tab.assert_called_once())
        smoke.check_chromium_engine()

    def test_navigation_requires_an_unobstructed_first_page(self):
        for state in ('{"command_bar":true}', '{}'):
            with self.subTest(state=state):
                smoke = object.__new__(smoke_test.SmokeTest)
                smoke.start_tab = Mock(return_value="start")
                smoke.instance = Mock()
                smoke.instance.control.return_value = state
                with self.assertRaisesRegex(smoke_test.CheckFailed, "startup command bar"):
                    smoke.check_navigation()
                smoke.instance.eval.assert_not_called()

    def test_navigation_catches_a_late_chromium_load(self):
        for engine in ("webkit", "ladybird"):
            with self.subTest(engine=engine):
                smoke = object.__new__(smoke_test.SmokeTest)
                smoke.options = SimpleNamespace(engine=engine)
                smoke.server = Mock()
                smoke.instance = Mock()
                smoke.instance.control.return_value = '{"command_bar":false}'
                smoke.instance.eval.side_effect = ["42", "Smoke Two", "Smoke One", "Smoke Two", 2]
                smoke.start_tab = Mock(return_value="start")
                smoke.mapped_engines = Mock(return_value=["OpenArc Framework"])
                with self.assertRaisesRegex(smoke_test.CheckFailed, "Chromium"):
                    smoke.check_navigation()
