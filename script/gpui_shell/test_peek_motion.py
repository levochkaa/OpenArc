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


def recorded_steps(root: Path) -> list[dict]:
    """Read both names used for the reference window without changing the recording."""
    steps = json.loads((root / "results.json").read_text())
    for step in steps:
        for key in ("sent_ms", "motion"):
            pair = step.get(key)
            if isinstance(pair, dict) and "appkit" in pair and "peer" not in pair:
                pair["peer"] = pair.pop("appkit")
    return steps


class PeekInputTests(unittest.TestCase):
    def test_reference_input_and_motion_keep_the_same_window(self):
        steps = [{"sent_ms": {"appkit": 1, "gpui": 2}, "motion": {"appkit": {"frames": 88}}},
                 {"sent_ms": {"peer": 3, "gpui": 4}}, {"name": "no recording"}]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "results.json"
            path.write_text(json.dumps(steps))
            first, second, third = recorded_steps(path.parent)
            self.assertEqual(first, {"sent_ms": {"peer": 1, "gpui": 2}, "motion": {"peer": {"frames": 88}}})
            self.assertEqual(second, steps[1])
            self.assertEqual(third, steps[2])
            self.assertEqual(json.loads(path.read_text()), steps)

    def test_card_zoom_does_not_change_its_tab(self):
        copy = SimpleNamespace(kind="peer", debugging_port=lambda: 12345)
        steps = {s["name"]: s for s in runner.PEEK_ZOOM_STEPS}
        result = {}

        def measure(action, tab, card):
            answers = [SimpleNamespace(stdout=str(value)) for value in (tab, card)]
            with patch.object(runner, "run", side_effect=answers):
                return runner.check_peek_scales(steps["peek-origin-" + action], copy, result)

        self.assertIsNone(measure("open", 2, 2))
        self.assertIsNotNone(measure("in", 2.2, 2))
        self.assertIsNotNone(measure("in", 2.2, 2.2))
        self.assertIsNotNone(measure("in", 2, 2))
        self.assertIsNone(measure("in", 2, 2.2000000477))
        self.assertIsNotNone(measure("reset", 2, 2.2))
        self.assertIsNone(measure("reset", 2, 2))
        self.assertIsNotNone(measure("open", 2, "nan"))
        self.assertIsNone(copy.peek_scales)
        self.assertIsNotNone(measure("in", 2, 2.2))

    def test_shift_click_uses_release_uptime(self):
        # Run the actual sender with an in-memory target and delayed press acknowledgement.
        mock = """
        globalThis.fetch = async () => ({ json: async () => [{type: "page", url: "peek.html"}] });
        globalThis.WebSocket = class {
          addEventListener(type, fn) { if (type === "open") fn(); if (type === "message") this.reply = fn; }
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

    def test_tab_switch_uses_action_uptime_after_both_lookups(self):
        for kind in ("peer", "gpui"):
            for step in (s for s in STEPS.values() if s.get("peek") == "press"):
                copy = runner.Copy(kind)
                copy.pid = 123
                rows = [{"id": "skip", "label": "Other"}, {"id": "target", "label": step["label"]}]
                answer = SimpleNamespace(stdout="2060.5", returncode=0)
                times = [2_000_000_000, 2_010_000_000, 2_100_000_000]
                with self.subTest(kind=kind, name=step["name"]), patch.object(copy, "elements", return_value=rows), \
                        patch.object(runner.time, "clock_gettime_ns", side_effect=times), \
                        patch.object(runner, "run", return_value=answer) as send:
                    self.assertEqual(runner.peek_input(step, copy, {}), 2060.5)
                    send.assert_called_once_with([str(runner.BIN / "ax"), "press", "123", "target", "--timed"])

    def test_press_never_falls_back_to_lookup_time(self):
        copy = runner.Copy("gpui")
        for stamp in ("", "bad", "nan", "1999", "2101"):
            with self.subTest(stamp=stamp), patch.object(runner, "run", return_value=SimpleNamespace(stdout=stamp)), \
                    patch.object(runner.time, "clock_gettime_ns", side_effect=[2_000_000_000, 2_100_000_000]), \
                    self.assertRaises(RuntimeError):
                copy.timed_press("target")

    def test_first_frame_can_arrive_before_its_display_time(self):
        with patch.object(runner.time, "clock_gettime_ns", side_effect=[1_000_000_000, 1_004_110_000]), \
                patch.object(runner.time, "sleep") as delay:
            runner.wait_for_peek_frame("START 1004.1")
            self.assertAlmostEqual(delay.call_args.args[0], 0.00411)
        with patch.object(runner.time, "clock_gettime_ns", return_value=1_000_000_000), \
                patch.object(runner.time, "sleep") as delay:
            runner.wait_for_peek_frame("START 998")
            delay.assert_not_called()
            for stamp in ("START", "START 0", "START nan", "START 99999", "error 998", "START 1004.1"):
                with self.subTest(stamp=stamp), self.assertRaises(RuntimeError):
                    runner.wait_for_peek_frame(stamp)

    def test_background_zoom_and_restore_use_the_same_key_event_in_both_apps(self):
        for name, chord in (("peek-zoomed", "cmd+="), ("peek-zoom-reset", "cmd+0"),
                            ("peek-restore-owner", "cmd+shift+t"), ("peek-restore-from-page", "cmd+shift+t")):
            for kind in ("peer", "gpui"):
                copy = Mock(kind=kind, gpui=kind == "gpui", pid=123)
                with self.subTest(name=name, kind=kind), patch.object(
                        runner, "run", return_value=SimpleNamespace(stdout="2060.5")) as post:
                    result = {}
                    self.assertEqual(runner.peek_input(STEPS[name], copy, result), 2060.5)
                    post.assert_called_once_with([str(runner.BIN / "ax"), "keycode", "123", chord])
                    self.assertEqual(result["input"], "keycode")
                    copy.keys.assert_not_called()

    def test_recording_timer_starts_after_input(self):
        calls = []
        first = runner.time.clock_gettime_ns(runner.time.CLOCK_UPTIME_RAW) / 1e6
        copy = Mock(kind="peer", pid=11, window=22, gpui=False)
        copy.bounds.return_value = (10, 20, 1280, 820)
        copy.keys.side_effect = lambda *a, **kw: calls.append("key") or 5000
        with patch.object(runner.subprocess, "Popen") as launch:
            recorder = launch.return_value.__enter__.return_value
            recorder.stdout.readline.side_effect = lambda: calls.append("frame") or f"START {first}"
            recorder.communicate.side_effect = lambda line, timeout: calls.append(line) or ("", "")
            recorder.returncode = 0
            self.assertEqual(runner.record_peek(STEPS["peek-closed"], copy, Path("."), {}), 5000)
            self.assertIn("--after-input", launch.call_args.args[0])
            self.assertEqual(calls, ["frame", "key", "\n"])


class PeekMotionTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name)
        self.copies = (runner.Copy("peer"), runner.Copy("gpui"))
        self.copies[0].window, self.copies[1].window = 21273, 21279

    def test_missing_or_static_frames_never_show_instant_motion(self):
        copy = runner.Copy("peer")
        copy.window = 1
        folder = self.out / "1"
        folder.mkdir()
        for t in (9, 11):
            Image.new("RGB", (32, 20), "green").save(folder / f"{t}.png")

        def measure(sent):
            return runner.analyse_motion("peek-open", self.out, (copy,), {"peer": sent}, self.out,
                                         peek=STEPS["peek-open"])["peer"]
        for sent in (8, 9, 11, 12):
            self.assertIn("problem", measure(sent))
        self.assertIsNone(measure(10)["starts_ms"])

    def test_closing_requires_the_card_and_then_its_underlying_page(self):
        copy = self.copies[0]
        folder = self.out / str(copy.window)
        folder.mkdir()
        for name, color, page in (("peek-second-closed", "blue", "#e8822a"),
                                  ("peek-restored-closed", "blue", "#e8822a"),
                                  ("peek-from-page-closed", "green", "#d8e4f0"),
                                  ("peek-closed", "green", "#d8e4f0")):
            card = runner.PEEK_COLORS[color]

            def measure(initial, final):
                for t, rgb in [(90, initial), (150, initial), (500, final)]:
                    image = Image.new("RGB", (320, 205), rgb)
                    if t == 500:  # Sidebar noise can give an otherwise frozen window real start and end times.
                        image.putpixel((2, 10), (120, 120, 120))
                    image.save(folder / f"{t}.png")
                return runner.analyse_motion(name, self.out, (copy,), {"peer": 100}, self.out,
                                             peek=STEPS[name])["peer"]

            self.assertIn("problem", measure(card, card))
            self.assertIn("problem", measure(page, page))
            if name == "peek-restored-closed":
                self.assertIn("problem", measure(card, "#d8e4f0"))
            self.assertNotIn("problem", measure(card, page))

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

    def test_document_timing_separates_fill_from_letters_on_either_sidebar_layout(self):
        for color, step, word in [("green", "peek-open", 63), ("blue", "peek-second-open", 47)]:
            rgb = runner.PEEK_COLORS[color]
            faint = tuple((c + 27) // 2 for c in rgb)
            for copy, center in zip(self.copies, [220, 420]):
                folder = self.out / str(copy.window)
                folder.mkdir(exist_ok=True)
                for time, fill, letters in [(90, None, False), (110, faint, copy.gpui), (120, rgb, copy.gpui),
                                            (140, rgb, True)]:
                    frame = Image.new("RGB", (640, 410), "black")
                    frame.paste("white", (10, 100, 75, 116))  # Outside the document.
                    if fill:
                        frame.paste(fill, (center - 160, 160 if time < 140 else 30, center + 160, 400))
                    if letters:
                        for x in range(center - word // 2, center + word // 2, 6):
                            frame.paste("white", (x, 200, x + 3, 216))
                    frame.save(folder / f"{time}.png")
            motion = runner.analyse_motion(step, self.out, self.copies, {"peer": 100, "gpui": 100},
                                           self.out, peek=STEPS[step])
            for copy in self.copies:
                facts = motion[copy.kind]
                self.assertNotIn("problem", facts)
                self.assertEqual(facts["page"]["changes_ms_px"][0], (20, 240))
                self.assertEqual(facts["document"], dict(tint_ms=10, partial_ms=10, full_ms=20,
                                                         label_ms=10 if copy.gpui else 40,
                                                         label_minus_full_ms=-10 if copy.gpui else 20))

    def test_document_timing_does_not_invent_a_fade_or_text(self):
        files = [self.out / f"{i}.png" for i in range(3)]
        image = Image.new("RGB", (400, 280), runner.PEEK_COLORS["blue"])
        Image.new("RGB", image.size, runner.PEEK_COLORS["green"]).save(files[0])
        image.save(files[2])
        image.paste("white", (174, 140, 226, 160))  # A solid block is not the word.
        image.save(files[1])

        def measure():
            return runner.peek_document(files, [-10, 10, 20], "blue")

        self.assertEqual(measure(), dict(tint_ms=10, partial_ms=None, full_ms=10, label_ms=None,
                                         label_minus_full_ms=None))
        Image.new("RGB", (399, 280)).save(files[1])
        self.assertIn("unavailable", measure())
        for f in files:
            Image.new("RGB", (32, 20), runner.PEEK_COLORS["blue"]).save(f)
        self.assertIn("unavailable", measure())

    def test_renderer_replacement_does_not_fade_the_page_under_readable_text(self):
        def check(partial, label, full):
            return runner.peek_document_problem(dict(partial_ms=partial, label_ms=label, full_ms=full))

        self.assertIsNone(check(None, 121.26, 87.93))
        self.assertIsNone(check(75, 84, 100))
        self.assertIsNone(check(75, 200, 100))
        self.assertIn("fade", check(75.89, 92.56, 242.56))
        self.assertIn("fade", check(81.16, 97.83, 264.5))
        self.assertIn("missing", check(80, None, 100))
        self.assertIn("missing", check(80, 100, None))
        self.assertIn("unavailable", runner.peek_document_problem({"unavailable": "frame size changed"}))

    @unittest.skipUnless(os.getenv("OPENARC_PEEK_LATE_LABEL_RECORDING"), "set a recording with late GPUI Blue text")
    def test_recorded_opening_with_late_blue_text(self):
        root = Path(os.environ["OPENARC_PEEK_LATE_LABEL_RECORDING"])
        results = {s["name"]: s for s in recorded_steps(root)}
        for name in ("peek-open", "peek-second-open"):
            result = results[name]
            frames = root / "frames" / name
            sent = result["sent_ms"]
            for copy in self.copies:
                # The two captures are sequential. Match by input time, never by the window number.
                windows = []
                for folder in frames.iterdir():
                    stamps = [float(f.stem) for f in folder.glob("*[0-9].png")]
                    if stamps and min(stamps) < sent[copy.kind] < max(stamps):
                        windows.append(int(folder.name))
                self.assertEqual(len(windows), 1)
                copy.window = windows[0]
            motion = runner.analyse_motion(name, frames, self.copies, sent, self.out, peek=STEPS[name])
            for copy in self.copies:
                facts = motion[copy.kind]
                for key, value in result["motion"][copy.kind].items():
                    if key != "document":
                        self.assertEqual(json.loads(json.dumps(facts[key])), value)
                self.assertIsNotNone(facts["document"]["label_ms"])
        self.assertLess(motion["peer"]["document"]["label_minus_full_ms"], 0)
        self.assertGreater(motion["gpui"]["document"]["label_minus_full_ms"], 0)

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
        for result in recorded_steps(root):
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
        for result in recorded_steps(root):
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
