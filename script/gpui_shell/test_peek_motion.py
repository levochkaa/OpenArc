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

    def test_missing_or_static_frames_never_show_instant_motion(self):
        copy = SimpleNamespace(kind="appkit", window=1)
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

    @unittest.skipUnless(RECORDING, "set OPENARC_PEEK_RECORDING to the original 24-step recording")
    def test_early_stop_in_original_recording(self):
        root = Path(RECORDING)
        copies = (SimpleNamespace(kind="appkit", window=21273), SimpleNamespace(kind="gpui", window=21279))
        checked = 0
        for result in json.loads((root / "results.json").read_text()):
            name = result["name"]
            if STEPS.get(name, {}).get("peek") != "keys":
                continue
            motion = runner.analyse_motion(name, root / "frames" / name, copies, result["sent_ms"], self.out,
                                           peek=STEPS[name])
            for copy in copies:
                self.assertGreater(motion[copy.kind]["frames"], 0)
                self.assertIn("problem", motion[copy.kind])
                checked += 1
        self.assertEqual(checked, 20)


if __name__ == "__main__":
    unittest.main()
