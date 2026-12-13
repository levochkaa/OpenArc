"""Offline checks for the Peek recorder and frame measurements."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

from PIL import Image

import parity as runner


STEPS = {step["name"]: step for step in runner.PEEK_STEPS}
RECORDING = os.getenv("OPENARC_PEEK_RECORDING")


class PeekInputTests(unittest.TestCase):
    def test_shift_click_uses_release_uptime(self):
        # Run the actual sender with an in-memory target and delayed press acknowledgement.
        mock = """
        globalThis.fetch = async () => ({ json: async () => [{type: "page", url: "peek.html"}] });
        globalThis.WebSocket = class {
          addEventListener(type, fn) { if (type === "open") fn(); else this.reply = fn; }
          send(message) {
            const {id, method, params} = JSON.parse(message);
            if (method !== "Input.dispatchMouseEvent" || params.modifiers !== 8) throw Error(message);
            setTimeout(() => this.reply({data: JSON.stringify({id, result: {}})}), 10);
          }
          close() {}
        };
        await import(process.argv[1]);
        """

        def run(command, **options):
            return subprocess.run(["node", "--input-type=module", "-e", mock, *command[1:]],
                                  check=True, capture_output=True, text=True, **options)

        copy = Mock(kind="gpui")
        result = {}
        with patch.object(runner, "run", run):
            sent = runner.peek_input(STEPS["peek-open"], copy, result)
        self.assertEqual(sent, result["gpui_click_ms"]["mouseReleased"])
        self.assertLess(result["gpui_click_ms"]["mousePressed"], sent)

    def test_wrong_clock_is_an_error(self):
        answer = SimpleNamespace(stdout='{"mousePressed": 0, "mouseReleased": 1}')
        with patch.object(runner, "run", return_value=answer), self.assertRaises(RuntimeError):
            runner.peek_input(STEPS["peek-open"], Mock(), {})

    def test_recording_timer_starts_after_input(self):
        calls = []
        copy = Mock(kind="appkit", pid=11, window=22, gpui=False)
        copy.bounds.return_value = (10, 20, 1280, 820)
        copy.keys.side_effect = lambda *a, **kw: calls.append("key") or 5000
        with patch.object(runner.subprocess, "Popen") as launch:
            recorder = launch.return_value.__enter__.return_value
            recorder.stdout.readline.side_effect = lambda: calls.append("frame") or "START"
            recorder.communicate.side_effect = lambda line, timeout: calls.append(line) or ("", "")
            recorder.returncode = 0
            self.assertEqual(runner.record_peek(STEPS["peek-zoomed"], copy, Path("."), {}), 5000)
            self.assertIn("--after-input", launch.call_args.args[0])
            self.assertEqual(calls, ["frame", "key", "\n"])


class PeekMotionTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name)
        self.copies = (runner.Copy("appkit"), runner.Copy("gpui"))
        self.copies[0].window, self.copies[1].window = 21273, 21279

    def test_missing_or_static_frames_never_show_instant_motion(self):
        copy = runner.Copy("appkit")
        copy.window = 1
        folder = self.out / "1"
        folder.mkdir()
        for t in (9, 11):
            Image.new("RGB", (32, 20), "green").save(folder / f"{t}.png")

        def measure(sent):
            return runner.analyse_motion("peek-open", self.out, (copy,), {"appkit": sent}, self.out,
                                         peek=STEPS["peek-open"])["appkit"]
        for sent in (8, 12):
            self.assertIn("problem", measure(sent))
        self.assertIsNone(measure(10)["starts_ms"])

    def test_zoom_requires_the_target_and_its_starting_size(self):
        for start, end in [(100, 110), (110, 125), (125, 100), (110, 100)]:
            motion = {}
            runner.check_peek_zoom(motion, (start, end), 100, [-1, 5, 20, 40], [start, start, end, end])
            self.assertEqual(motion["zoom"]["reached_ms"], 20)
        for widths in ([100, 100], [110, 110], [100, 125], [125, 110], [None, 110], [100, None]):
            motion = {}
            runner.check_peek_zoom(motion, (100, 110), 100, [-1, 10], widths)
            self.assertIn("problem", motion)

    def test_zoom_timing_ignores_changes_outside_the_label(self):
        copy = SimpleNamespace(kind="gpui", window=1, peek_label_width=100)
        folder = self.out / "1"
        folder.mkdir()
        for t, width in [(9, 100), (11, 100), (21, 110)]:
            image = Image.new("RGB", (640, 410), runner.PEEK_COLORS["green"])
            image.paste("white", (320, 200, 320 + width, 220))
            if t > 10:
                image.paste("black", (500, 0, 630, 40))
            image.save(folder / f"{t}.png")
        motion = runner.analyse_motion("peek-zoomed", self.out, (copy,), {"gpui": 10}, self.out,
                                       peek=STEPS["peek-zoomed"])["gpui"]
        self.assertEqual(motion["zoom"]["reached_ms"], 11)

    def test_repeated_open_and_tab_restore_have_different_motion(self):
        for opening, heights in [(True, [0, 200, 200]), (True, [200, 120, 200]),
                                 (False, [0, 120, 200]), (False, [0, 200, 0, 200])]:
            motion = {}
            runner.check_peek_transition(motion, opening, list(range(len(heights))), heights)
            self.assertIn("problem", motion)
        motion = {}
        runner.check_peek_transition(motion, True, [-1, 10, 20], [0, 120, 180], original=200)
        self.assertIn("problem", motion)

    @unittest.skipUnless(RECORDING, "set OPENARC_PEEK_RECORDING to the original 24-step recording")
    def test_original_open_and_restore_curves(self):
        root = Path(RECORDING)
        checked = []
        for result in json.loads((root / "results.json").read_text()):
            name = result["name"]
            if "card_color" not in STEPS.get(name, {}):
                continue
            motion = runner.analyse_motion(name, root / "frames" / name, self.copies, result["sent_ms"], self.out,
                                           peek=STEPS[name])
            for copy in self.copies:
                facts = motion[copy.kind]
                self.assertNotIn("problem", facts)
                self.assertTrue(facts["page"]["changes_ms_px"])
                for key in ("starts_ms", "ends_ms", "changed"):
                    self.assertEqual(facts[key], result["motion"][copy.kind][key])
            checked.append(name)
        self.assertEqual(checked, ["peek-open", "peek-second-open", "peek-tab-back", "peek-second-back",
                                   "peek-first-again", "peek-reopened"])

    @unittest.skipUnless(RECORDING, "set OPENARC_PEEK_RECORDING to the original 24-step recording")
    def test_original_zoom_states_from_next_steps(self):
        # Only the next step shows the result. These are state observations, never input latencies.
        root = Path(RECORDING) / "frames"
        names = ["peek-zoomed", "peek-zoom-reset", "peek-find", "peek-front-zoomed", "peek-front-find",
                 "peek-card-zoomed", "peek-card-zoom-reset", "peek-closed"]
        for window, expected in [("21273", [63, 69, 63, 63, 69, 69, 79, 63]),
                                 ("21279", [63, 63, 63, 63, 69, 69, 79, 63])]:
            widths = [runner.peek_label_width(runner.load(min((root / name / window).glob("*.png"))))
                      for name in names]
            self.assertEqual(widths, expected)

    @unittest.skipUnless(RECORDING, "set OPENARC_PEEK_RECORDING to the original 24-step recording")
    def test_early_stop_in_original_recording(self):
        root = Path(RECORDING)
        checked = 0
        for result in json.loads((root / "results.json").read_text()):
            name = result["name"]
            if STEPS.get(name, {}).get("peek") != "keys":
                continue
            motion = runner.analyse_motion(name, root / "frames" / name, self.copies, result["sent_ms"], self.out,
                                           peek=STEPS[name])
            for copy in self.copies:
                self.assertGreater(motion[copy.kind]["frames"], 0)
                self.assertIn("problem", motion[copy.kind])
                checked += 1
        self.assertEqual(checked, 20)


if __name__ == "__main__":
    unittest.main()
