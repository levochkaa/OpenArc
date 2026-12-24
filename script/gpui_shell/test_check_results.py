"""A successful state read cannot stand in for an action that never ran."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import checks


class CheckResultsTests(unittest.TestCase):
    def session_fixture(self):
        driver = Mock(engine="webkit", site="localhost", local_site="localhost")
        driver.name = "linux"
        driver.state.return_value = dict(space="A", url="https://example.test", favorites=[], pinned=["Blue"], tabs=["Green"])
        session = dict(active="chrome", space="a", selected="g", tabs=[
            dict(id="b", space="a", url="https://blue.test", placement="SpacePinned", folder=None, rank=0, engine=None),
            dict(id="g", space="a", url=driver.state()["url"], placement="Temporary", folder=None, rank=None, engine="chrome"),
        ])
        driver.command.side_effect = lambda cmd, **kw: json.dumps(session) if cmd == "engine-session" else driver.reply
        return driver, session

    def test_direct_webview_launch_restarts_and_checks_the_selected_engine(self):
        driver, session = self.session_fixture()
        action, verify = next(step[1:] for step in checks.webview_scenario(driver) if step[0] == "switch-to-chromium")
        before = driver.state()
        driver.state.return_value = {}
        with self.assertRaisesRegex(RuntimeError, "missing session snapshot"):
            action()
        driver.state.return_value = before
        driver.reply = "relaunch chrome"
        action()
        driver.restart_with_preferences.assert_called_once_with()
        session["active"] = "webkit"
        self.assertTrue(verify(before))
        session["active"] = "chrome"
        for change in [dict(pinned=[]), dict(url="about:blank"), dict(space="B"), dict(tabs=[])]:
            self.assertTrue(verify({**before, **change}))
        self.assertEqual(verify(before), [])
        driver.reply = "live chrome"
        action()
        driver.restart_with_preferences.assert_called_once_with()
        driver.reply = "error: unavailable"
        with self.assertRaises(RuntimeError):
            action()

    def test_switch_rejects_substitution_and_a_live_background_tab_instead_of_the_selection(self):
        driver, session = self.session_fixture()
        before = checks.engine_session(driver, driver.state())[0]
        blue, green = session["tabs"]
        for field, value in [("id", "replacement"), ("url", "https://other.test"), ("placement", "Temporary"),
                             ("space", "b"), ("folder", "news"), ("engine", "webkit")]:
            with patch.dict(blue, {field: value}):
                self.assertTrue(checks.verify_engine(driver, driver.state(), "chrome", before))
        green["engine"] = None
        self.assertTrue(checks.verify_engine(driver, driver.state(), "chrome", before))
        blue["engine"] = "chrome"
        self.assertTrue(checks.verify_engine(driver, driver.state(), "chrome", before))
        session["active"] = "ladybird"
        blue["engine"] = None
        self.assertTrue(checks.verify_engine(driver, driver.state(), "ladybird", before))

    def test_certificate_reply_must_be_a_positive_count(self):
        driver, _ = self.session_fixture()
        verify = next(step[2] for step in checks.webview_scenario(driver) if step[0] == "certificates")
        for driver.reply in ("0", "", "error: no page", "-1", "2.5"):
            self.assertTrue(verify({}))
        driver.reply = "2"
        self.assertEqual(verify({}), [])

    def run_steps(self, names, action):
        driver = Mock(engine="chrome")
        driver.state.return_value = {"shown": "Keys"}
        driver.stop.return_value = []
        driver.collect.return_value = {}
        steps = [("fixture", action, dict(shown="Keys"))]
        with tempfile.TemporaryDirectory() as root:
            driver.report = Path(root)
            with patch.object(checks, "scenario", return_value=steps), patch("checks.time.sleep"), \
                    self.assertRaises(SystemExit) as result:
                checks.run(driver, names)
            driver.stop.assert_called_once()
            rows = json.loads((driver.report / "results.json").read_text())
            return result.exception.code, rows

    def test_refused_shortcut_cannot_pass_on_an_unchanged_sidebar(self):
        from windows_check import Windows
        driver = Windows()
        with patch.object(driver, "window", return_value=(900, 650)), \
                patch("windows_check.windows", return_value="the shell did not come to the front"):
            with self.assertRaisesRegex(RuntimeError, "did not come to the front"):
                driver.page_shortcut(0.6, 0.5, "ctrl+s")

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


class ShellUiTests(unittest.TestCase):
    def step(self, driver, name):
        return next(step[1:] for step in checks.shell_ui_steps(driver, Mock()) if step[0] == name)

    @patch("checks.time.sleep")
    def test_source_after_optional_page_actions(self, _sleep):
        from unittest.mock import call

        for extra in ([], ["Cast…"]):
            driver = Mock()
            driver.state.return_value = {"menu": ["Back", "Forward", "Reload", *extra, "Translate", "-",
                                                   "View Page Source", "Inspect"]}
            action, _ = self.step(driver, "page-menu-chosen")
            action()
            self.assertEqual(driver.key.call_args_list, [call("Up"), call("Up"), call("Return")])

    def test_close_archive_after_cancelling_the_prompt(self):
        driver = Mock()
        action, check = self.step(driver, "app-dialog-library-closed")
        driver.system_dialog.side_effect = [False, True, True, False]
        with self.assertRaisesRegex(RuntimeError, "missing Archive"):
            action()
        action()
        driver.close_system_dialog.assert_called_once_with("Archive — Default")
        driver.command.assert_not_called()
        state = {"library": None, "dialog": None}
        self.assertTrue(check(state))
        self.assertFalse(check(state))


class DocumentDownloadTests(unittest.TestCase):
    def test_a_previous_download_is_not_evidence_for_the_next_engine(self):
        driver = Mock(site="example.test", downloads_folder=r"C:\Test Downloads")
        previous = r"paper.pdf Complete C:\Test Downloads\paper.pdf"
        driver.state.return_value = {"download_items": [previous]}
        _, start, check = checks.document_download(driver, Mock(), "ladybird-download")
        start()
        self.assertTrue(check(driver.state()))
        path = r"C:\Test Downloads\paper (1).pdf"
        self.assertTrue(check({"download_items": [f"paper (1).pdf Running {path}", previous]}))
        driver.downloaded.assert_not_called()
        self.assertFalse(check({"download_items": [f"paper (1).pdf Complete {path}", previous]}))
        driver.downloaded.assert_called_once_with(path)

    def test_a_sibling_directory_is_not_the_download_folder(self):
        driver = Mock(site="example.test", downloads_folder="/tmp/tests")
        _, _, check = checks.document_download(driver, Mock(), "download")
        self.assertTrue(check({"download_items": ["paper.pdf Complete /tmp/tests-other/paper.pdf"]}))
        driver.downloaded.assert_not_called()


class PrivateWindowTests(unittest.TestCase):
    def test_read_and_close_only_the_private_window_when_focus_changes(self):
        driver = Mock()
        driver.name = "windows"
        driver.state.return_value = {"incognito": True}
        steps = {name: (action, check) for name, action, check in checks.profile_steps(driver, Mock())}
        regular = "0 front first 0 0 800 600 Storage kept"
        private = "1 back first 8 8 800 600 Storage none"
        driver.command.return_value = regular.replace("front", "back") + "; " + private.replace("back", "front")
        steps["incognito-window"][0]()
        driver.state.return_value = {"incognito": False, "shown": "Storage kept"}
        driver.command.return_value = regular + "; " + private.replace("none", "kept")
        check = steps["incognito-storage"][1]
        self.assertTrue(check(driver.state()))
        with self.assertRaises(RuntimeError):
            steps["incognito-closed"][0]()
        driver.close_system_dialog.assert_not_called()
        driver.command.return_value = regular + "; " + private
        self.assertFalse(check(driver.state()))
        driver.close_system_dialog.side_effect = lambda title: setattr(driver.command, "return_value", regular)
        steps["incognito-closed"][0]()
        driver.close_system_dialog.assert_called_once_with("Storage none")


class CheckControlTests(unittest.TestCase):
    def test_retry_while_the_windows_file_is_being_rewritten(self):
        import errno
        from io import StringIO
        from check_control import serve

        with tempfile.TemporaryDirectory() as root, patch("check_control.time.sleep"):
            replies = StringIO()
            with patch.object(Path, "read_bytes", side_effect=[OSError(errno.ENODATA, "no data"), b"1 ok\r\n"]):
                serve(Path(root) / "control", [json.dumps([1, "state", 1])], replies)
            self.assertEqual(json.loads(replies.getvalue()), "ok")

    def test_broken_pipe_does_not_interrupt_shutdown(self):
        driver = checks.Driver()
        process = driver.control_process = Mock()
        process.stdin.close.side_effect = BrokenPipeError()
        driver.close_control()
        process.wait.assert_called_once()
        process.stdout.close.assert_called_once()
        self.assertIsNone(driver.control_process)

    def test_ignore_old_answers_and_incomplete_lines(self):
        from io import StringIO
        from check_control import serve

        with tempfile.TemporaryDirectory() as root:
            control = Path(root) / "check-control.txt"
            answers = control.with_suffix(".out")
            answers.write_bytes(b"1 old\n2 par\xe2")
            replies = StringIO()
            with patch("check_control.time.sleep", side_effect=lambda _: answers.write_text("1 old\nmore\n2 page ✓\n")):
                serve(control, [json.dumps([2, "state", 1]), json.dumps([3, "state", 0])], replies)
            self.assertEqual(control.read_text(), "state\nstate\n")
            self.assertEqual([json.loads(line) for line in replies.getvalue().splitlines()], ["page ✓", None])
