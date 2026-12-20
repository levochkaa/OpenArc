"""Background window checks must distinguish intercepted sheet requests from activation."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import parity


SHEET = "parity-background: blocked AppKit sheet attention request"


class BackgroundEvents(unittest.TestCase):
    def test_display_rearrangement_moves_the_placement_target_and_preserves_events(self):
        display = object.__new__(parity.RunDisplay)
        display.frame = (2560, 1440, 1600, 1000)
        display.events = []
        with patch.object(parity, "WINDOW_FRAME", (2640, 1500, 1280, 820)), patch.object(parity, "log"):
            display.process = unittest.mock.Mock(stdout=["origin -1600 0", "moved 2 3"])
            display._read()
            self.assertEqual(display.frame, (-1600, 0, 1600, 1000))
            self.assertEqual(parity.WINDOW_FRAME, (-1520, 60, 1280, 820))
            self.assertEqual(display.take_events(), ["moved 2 3"])

    def test_no_completed_drop_without_drag(self):
        steps = {s["name"]: s for s in parity.SCENARIO}
        for name in ("drag-to-pinned-dropped", "drag-into-folder-dropped", "folder-collapse", "folder-expand"):
            step = steps[name]
            drag = step["requires_drag"]
            for previous in ([], [{"name": drag, "skipped": "no pointer"}], [{"name": drag, "gpui_problem": "no tab"}]):
                result = {"differs": 0.8}
                parity.check_drag_setup(step, previous, result)
                self.assertIn("setup_skipped", result)
                self.assertEqual(result["differs"], 0.8)
            result = {}
            parity.check_drag_setup(step, [{"name": drag, "differs": 0.01}], result)
            self.assertNotIn("setup_skipped", result)

    def test_replaced_log_of_the_same_size_does_not_hide_a_request(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(parity, "_LOG_READ", {}):
            with patch.object(parity, "WORK", Path(tmp)):
                path = Path(tmp) / "peer.log"
                path.write_text("parity-background: old request\n")
                self.assertEqual(parity.background_notes(), ["peer: parity-background: old request"])
                other = Path(tmp) / "replacement"
                other.write_text("parity-background: new request\n")
                other.replace(path)
                self.assertEqual(parity.background_notes(), ["peer: parity-background: new request"])
                with path.open("a") as file:
                    file.write("parity-background: activation request stopped\n")
                self.assertEqual(parity.background_notes(), ["peer: parity-background: activation request stopped"])

    def test_activation_during_launch_reaches_first_step(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            with patch.object(parity, "WORK", out), patch.object(parity, "_LOG_READ", {}):
                path = out / "peer.log"
                path.write_text("parity-background: old request\n")
                parity.start_background_monitoring()
                with path.open("a") as file:
                    file.write("parity-background: activation request stopped\n")
                (out / "gpui.log").write_text("parity-background: activated, deactivating\n")
                result = {}
                parity.record_screen_events(result, [], parity.background_notes())
                self.assertEqual(result["screen_problem"], "gpui: parity-background: activated, deactivating; "
                                 "peer: parity-background: activation request stopped")
                self.assertEqual(parity.background_notes(), [])

    def test_both_copies_report_every_intercepted_sheet_once(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            with patch.object(parity, "WORK", out), patch.object(parity, "_LOG_READ", {}):
                for name in ("peer", "gpui"):
                    (out / f"{name}.log").write_text(f"{SHEET}\n{SHEET}\n")
                result = {"name": "confirmation", "differs": 0}
                parity.record_screen_events(result, [], parity.background_notes())
                self.assertEqual(parity.background_notes(), [])
                self.assertNotIn("screen_problem", result)
                self.assertEqual(result["blocked_sheet_requests"], [f"gpui: {SHEET}"] * 2 + [f"peer: {SHEET}"] * 2)
                self.assertEqual(parity.report([result], out).read_text().count(SHEET), 4)

    def test_only_the_exact_log_note_is_recognized(self):
        for failure in ("peer: parity-background: attention requested",
                        "gpui: parity-background: activation request stopped",
                        "peer: parity-background: activated, deactivating",
                        f"gpui: {SHEET} and activated", f"other: {SHEET}"):
            with self.subTest(failure=failure):
                result = {}
                parity.record_screen_events(result, [], [f"gpui: {SHEET}"] * 12 + [failure])
                self.assertEqual(result["screen_problem"], failure)
                self.assertEqual(len(result["blocked_sheet_requests"]), 12)

    def test_display_events_always_fail_even_when_the_text_matches(self):
        events = ["moved to another display", f"peer: {SHEET}"]
        result = {"front_problem": "activation"}
        parity.record_screen_events(result, events, [f"peer: {SHEET}"])
        self.assertEqual(result["screen_problem"], "; ".join(events))
        self.assertEqual(result["front_problem"], "activation")


if __name__ == "__main__":
    unittest.main()
