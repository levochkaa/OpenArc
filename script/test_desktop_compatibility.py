import csv
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from desktop_compatibility import COMMON, matrix


def desktop(name, *problems):
    return dict(name=name, ok=not problems, problems=list(problems), before={}, state={})


def smoke(*checks, engine="chrome"):
    return dict(facts={"engine": engine}, checks=list(checks))


class DesktopCompatibilityTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def report(self, data, kind="desktop", **metadata):
        run = dict(id="run", platform="linux", version="22.04", arch="x86_64", ui="gpui",
                   engine="chrome", mode="native", build="debug-1", kind=kind)
        if kind in ("ui", "smoke", "build"):
            run.update(platform="macos", version="26", arch="arm64",
                       ui="appkit+gpui" if kind == "ui" else "appkit")
        if kind == "build":
            run.update(engine="bundle", mode="build-only")
        run.update(metadata)
        if data is not None:
            run["source"] = run["id"] + ".json"
            (self.root / run["source"]).write_text(data if isinstance(data, str) else json.dumps(data))
        return run

    def cells(self, *runs):
        return {(row["id"], row["engine"], row["scenario"]): row
                for row in matrix({"runs": list(runs)}, self.root)}

    def test_legacy_extension_results_require_escape_to_close_the_popup(self):
        for details, expected in (({"closed_on_escape": False}, "fail"),
                                  ({"closed_on_escape": True}, "review"),
                                  ({"closed_on_escape": True, "shell_received_escape": False}, "fail"),
                                  ({"closed_on_escape": True, "shell_received_escape": True}, "pass"),
                                  ({}, "review")):
            run = self.report(smoke(dict(name="extension-popup", status="pass", details=details)), "smoke")
            result = self.cells(run)["run", "chrome", "extension-popup"]
            self.assertEqual(result["status"], expected)

    def test_windows_page_shortcuts_assert_the_actual_engine(self):
        for engine in ("webview2", "ladybird"):
            for failures, expected in (((), "pass"), (("wrong engine",), "fail")):
                run = self.report([desktop("page-key-open", *failures), desktop("page-key-kept")],
                                  platform="windows", engine=engine)
                cells = self.cells(run)
                self.assertEqual(cells["run", engine, "page-key-open"]["status"], expected)
                self.assertEqual(cells["run", engine, "page-key-kept"]["status"],
                                 "review" if failures else "pass")

    def test_shared_scenarios_and_evidence(self):
        linux = self.report([desktop("window"), desktop("find-matches", "no match")])
        mac = self.report(smoke(dict(name="find-in-page", status="pass")), "smoke", id="mac")
        cells = self.cells(linux, mac)
        self.assertEqual(len(cells), len(COMMON) * 2)
        found = cells["mac", "chrome", "find-matches"]
        self.assertEqual(found["check"], "find-in-page")
        self.assertEqual(found["source"], "mac.json#/checks/0")
        self.assertEqual(found["sha256"], hashlib.sha256((self.root / "mac.json").read_bytes()).hexdigest())
        self.assertEqual(found["build"], "debug-1")
        self.assertEqual(found["status"], "pass")
        failure = cells["run", "chrome", "find-matches"]
        self.assertEqual(failure["source"], "run.json#/1")
        self.assertEqual(failure["status"], "fail")
        self.assertEqual(failure["reason"], "no match")
        self.assertEqual(cells["mac", "chrome", "window"]["status"], "skip")
        self.assertTrue(cells["mac", "chrome", "window"]["reason"])

    def test_engine_switches_and_capture_only_steps(self):
        run = self.report([desktop("ladybird-switch"), desktop("ladybird-find"),
                           desktop("ladybird-dialog-page", "missing"), desktop("ladybird-back"),
                           desktop("settings-max"), desktop("settings-panes-closed")])
        cells = self.cells(run)
        self.assertEqual(cells["run", "ladybird", "find-matches"]["status"], "pass")
        self.assertEqual(cells["run", "ladybird", "dialog-page"]["status"], "fail")
        self.assertEqual(cells["run", "chrome", "dialog-page"]["status"], "skip")
        self.assertEqual(cells["run", "chrome", "ladybird-back"]["status"], "pass")
        self.assertEqual(cells["run", "chrome", "settings-max"]["status"], "review")
        self.assertEqual(cells["run", "chrome", "settings-panes-closed"]["status"], "pass")

    def test_failed_or_missing_switch_never_passes_on_the_target(self):
        for prefix in ([], [desktop("ladybird-switch", "timeout")]):
            run = self.report([*prefix, desktop("ladybird-download"), desktop("ladybird-back", "timeout"),
                               desktop("chat-show")])
            cells = self.cells(run)
            self.assertEqual(cells["run", "ladybird", "download"]["status"], "review")
            self.assertEqual(cells["run", "chrome", "chat-show"]["status"], "review")

    def test_system_web_views(self):
        for platform, engine in (("linux", "webkitgtk"), ("windows", "webview2")):
            run = self.report([desktop(name) for name in ("window", "webview-active", "print",
                               "shortcut-from-page", "switch-to-chromium", "switch-back", "webview-after-switch")],
                              platform=platform, engine=engine)
            cells = self.cells(run)
            self.assertEqual(cells["run", engine, "window"]["status"], "review")
            self.assertEqual(cells["run", engine, "print"]["status"], "pass" if platform == "linux" else "review")
            self.assertEqual(cells["run", engine, "page-shortcut"]["status"], "pass")
            self.assertEqual(cells["run", "chrome", "switch-to-chromium"]["status"], "pass")
            self.assertEqual(cells["run", engine, "webview-after-switch"]["status"], "pass")

    def test_ui_pairs_have_no_automatic_pixel_threshold(self):
        run = self.report([
            dict(name="window", differs=0, compare="window.png", screen_problem="attention"),
            dict(name="motion", differs=0.005, motion={"gpui": {"starts_ms": 35}}),
            dict(name="drag", skipped="needs pointer"),
            dict(name="download", differs=0, appkit_skipped="needs hover"),
            dict(name="reload", run_problem="timeout", differs=1),
            dict(name="menu", differs=0, menu_missing=["Close"]),
            dict(name="popup", gpui_problem="no popup", differs=0),
        ], "ui")
        cells = self.cells(run)
        for name, status in (("window", "review"), ("motion", "review"), ("drag", "skip"),
                             ("download", "skip"), ("reload", "fail"), ("menu", "fail"), ("popup", "fail")):
            self.assertEqual(cells["run", "chrome", name]["status"], status)
        self.assertIn("needs hover", cells["run", "chrome", "download"]["reason"])

    def test_mac_gpui_reference_and_legacy_comparison(self):
        steps = [dict(name="window", differs=0), dict(name="agent-heading", differs=0, unreferenced=True),
                 dict(name="agent-handoff", differs=1, clipboard_problem="clipboard changed")]
        run = self.report(steps, "ui", ui="gpui")
        legacy = self.report([dict(name="window", differs=0.1)], "ui", id="legacy")
        cells = self.cells(run, legacy)
        self.assertEqual(cells["run", "chrome", "window"]["status"], "review")
        self.assertEqual(cells["run", "chrome", "agent-heading"]["status"], "review")
        self.assertEqual(cells["run", "chrome", "agent-handoff"]["status"], "fail")
        self.assertEqual(cells["legacy", "chrome", "window"]["status"], "review")
        for invalid in (dict(run, platform="linux"), dict(run, ui="appkit")):
            with self.assertRaises(ValueError):
                self.cells(invalid)

    def test_smoke_engine_and_rosetta(self):
        run = self.report(smoke(
            dict(name="architecture", status="pass", details={"host": "arm64", "wanted": "x86_64"}),
            dict(name="sandbox", status="pass"), dict(name="plugins", status="fail", evidence="timeout"),
            dict(name="cast-dialog", status="skip", evidence="--no-gui"),
            dict(name="passkeys", status="warn", evidence="no entitlement"), engine="webkit"),
            "smoke", engine="webkit", arch="x86_64", mode="emulated")
        cells = self.cells(run)
        self.assertEqual(cells["run", "webkit", "sandbox"]["mode"], "emulated")
        self.assertEqual(cells["run", "webkit", "plugins"]["status"], "fail")
        self.assertEqual(cells["run", "webkit", "passkeys"]["status"], "warn")
        self.assertEqual(cells["run", "webkit", "cast-dialog"]["reason"], "--no-gui")
        for change in (dict(mode="native"), dict(arch="arm64"), dict(engine="chrome")):
            with self.assertRaises(ValueError):
                self.cells({**run, **change})

    def test_build_and_unavailable_target_are_separate(self):
        run = self.report("OpenArc Release build succeeded\nexit 0\n", "build", mode="build-only")
        missing = self.report(None, "skip", id="arm", platform="windows", arch="arm64",
                              reason="device unavailable", build="unbuilt")
        cells = self.cells(run, missing)
        self.assertEqual(cells["run", "bundle", "build"]["status"], "built")
        self.assertEqual(cells["run", "bundle", "sandbox"]["status"], "skip")
        self.assertEqual(cells["arm", "chrome", "window"]["reason"], "device unavailable")
        self.assertFalse(any(row["status"] == "pass" for row in cells.values()))
        for bad in (missing, dict(missing, reason=""), dict(run, mode="native"),
                    self.report("OpenArc Debug build succeeded\nexit 1", "build", mode="build-only")):
            with self.assertRaises(ValueError):
                self.cells(bad)

    def test_windows_cross_build_needs_a_matching_executable_and_hash(self):
        path = "target/aarch64-pc-windows-msvc/debug/openarc.exe"
        arch = f"{path}: PE32+ executable (GUI) Aarch64, for MS Windows"
        digest = f"{'b' * 64}  {path}"
        def report(lines, arch="arm64"):
            return self.report("\n".join(lines), "build", platform="windows", arch=arch, ui="gpui")
        cells = self.cells(report([arch, digest]))
        self.assertEqual(cells["run", "bundle", "shell-architecture"]["status"], "built")
        self.assertEqual(cells["run", "bundle", "window"]["status"], "skip")
        for bad in ([arch], [digest], [arch, digest, "exit 1"], [arch, digest + ".old"],
                    [arch.replace("Aarch64", "x86-64"), digest], ["OpenArc Release build succeeded"]):
            with self.assertRaises(ValueError):
                self.cells(report(bad))
        with self.assertRaises(ValueError):
            self.cells(report([arch, digest], "x86_64"))

    def test_bundle_check_is_independent_of_app_compilation(self):
        log = ("error: Contents/Frameworks/helper has no x86_64 (it has arm64)\n"
               "error: 1 of 2 Mach-O files in OpenArc.app lack an architecture of 'arm64 x86_64': build")
        run = self.report(log, "build", arch="x86_64")
        self.assertEqual(self.cells(run)["run", "bundle", "bundle-architecture"]["status"], "fail")
        for mismatch in (dict(run, arch="arm64"), dict(run, engine="chrome")):
            with self.assertRaises(ValueError):
                self.cells(mismatch)
        run = self.report("All 2 Mach-O files in OpenArc.app are arm64 x86_64", "build")
        self.assertEqual(self.cells(run)["run", "bundle", "bundle-architecture"]["status"], "built")
        with self.assertRaises(ValueError):
            self.cells(self.report("All 0 Mach-O files in OpenArc.app are arm64", "build"))

    def test_direct_ladybird_launch_needs_an_engine_assertion(self):
        for platform in ("windows", "linux"):
            run = self.report([desktop("window"), desktop("ladybird-page"), desktop("ladybird-find")],
                              platform=platform, engine="ladybird", profile="restored")
            cells = self.cells(run)
            self.assertEqual(cells["run", "ladybird", "window"]["status"], "review")
            self.assertEqual(cells["run", "ladybird", "page"]["status"], "pass")
            self.assertEqual(cells["run", "ladybird", "find-matches"]["profile"], "restored")
            for step in ("webview-page", "ladybird-back", "switch-to-chromium"):
                with self.assertRaises(ValueError):
                    self.cells(self.report([desktop(step)], platform=platform, engine="ladybird"))
            failed = self.report([desktop("ladybird-page", "wrong engine"), desktop("ladybird-find")],
                                 platform=platform, engine="ladybird")
            self.assertEqual(self.cells(failed)["run", "ladybird", "find-matches"]["status"], "review")

    def test_failed_architecture_does_not_certify_other_checks(self):
        run = self.report(smoke(dict(name="sandbox", status="pass"),
                                dict(name="architecture", status="fail", evidence="wrong slice")), "smoke")
        cells = self.cells(run)
        self.assertEqual(cells["run", "chrome", "architecture"]["status"], "fail")
        self.assertEqual(cells["run", "chrome", "sandbox"]["status"], "review")

    def test_reject_bad_reports_and_ambiguous_runs(self):
        for data, kind in (([], "desktop"), ([desktop("window")] * 2, "desktop"),
                           ([dict(name="window", ok=True, problems=["error"])], "desktop"),
                           ([desktop("webview-active")], "desktop"), ([desktop("window")], "ui"),
                           (smoke(dict(name="plugins", status="unknown")), "smoke")):
            with self.subTest(kind=kind, data=data), self.assertRaises(ValueError):
                self.cells(self.report(data, kind))
        run = self.report([desktop("window")])
        for bad in (dict(run, ui="appkit"), dict(run, build=""), dict(run, engine="webkit"),
                    dict(run, mode="build-only")):
            with self.assertRaises(ValueError):
                self.cells(bad)
        with self.assertRaises(ValueError):
            self.cells(run, run)

    def test_cli_paths_csv_escaping_and_no_partial_output(self):
        run = self.report([desktop("window", "one, two\nthree")])
        manifest = self.root / "runs.json"
        command = [sys.executable, str(Path(__file__).with_name("desktop_compatibility.py")), str(manifest)]
        manifest.write_text(json.dumps({"runs": [run]}))
        output = subprocess.check_output(command, text=True)
        rows = list(csv.DictReader(output.splitlines(keepends=True)))
        self.assertEqual(next(x for x in rows if x["scenario"] == "window")["reason"], "one, two\nthree")
        manifest.write_text(json.dumps({"runs": [run, dict(run, id="later", source="missing")]}))
        result = subprocess.run(command, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(result.stdout)


if __name__ == "__main__":
    unittest.main()
