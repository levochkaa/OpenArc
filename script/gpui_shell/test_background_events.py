"""Background window checks must distinguish intercepted sheet requests from activation."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import parity


SHEET = "parity-background: blocked AppKit sheet attention request"


class BackgroundEvents(unittest.TestCase):
    def test_replaced_log_of_the_same_size_does_not_hide_a_request(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(parity, "_LOG_READ", {}):
            with patch.object(parity, "WORK", Path(tmp)):
                path = Path(tmp) / "appkit.log"
                path.write_text("parity-background: old request\n")
                self.assertEqual(parity.background_notes(), ["appkit: parity-background: old request"])
                other = Path(tmp) / "replacement"
                other.write_text("parity-background: new request\n")
                other.replace(path)
                self.assertEqual(parity.background_notes(), ["appkit: parity-background: new request"])
                with path.open("a") as file:
                    file.write("parity-background: activation request stopped\n")
                self.assertEqual(parity.background_notes(), ["appkit: parity-background: activation request stopped"])

    def test_activation_during_launch_reaches_first_step(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            with patch.object(parity, "WORK", out), patch.object(parity, "_LOG_READ", {}):
                path = out / "appkit.log"
                path.write_text("parity-background: old request\n")
                parity.start_background_monitoring()
                with path.open("a") as file:
                    file.write("parity-background: activation request stopped\n")
                (out / "gpui.log").write_text("parity-background: activated, deactivating\n")
                result = {}
                parity.record_screen_events(result, [], parity.background_notes())
                self.assertEqual(result["screen_problem"], "appkit: parity-background: activation request stopped; "
                                 "gpui: parity-background: activated, deactivating")
                self.assertEqual(parity.background_notes(), [])

    def test_both_copies_report_every_intercepted_sheet_once(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            with patch.object(parity, "WORK", out), patch.object(parity, "_LOG_READ", {}):
                for name in ("appkit", "gpui"):
                    (out / f"{name}.log").write_text(f"{SHEET}\n{SHEET}\n")
                result = {"name": "confirmation", "differs": 0}
                parity.record_screen_events(result, [], parity.background_notes())
                self.assertEqual(parity.background_notes(), [])
                self.assertNotIn("screen_problem", result)
                self.assertEqual(result["blocked_sheet_requests"], [f"appkit: {SHEET}"] * 2 + [f"gpui: {SHEET}"] * 2)
                self.assertEqual(parity.report([result], out).read_text().count(SHEET), 4)

    def test_only_the_exact_log_note_is_recognized(self):
        for failure in ("appkit: parity-background: attention requested",
                        "gpui: parity-background: activation request stopped",
                        "appkit: parity-background: activated, deactivating",
                        f"gpui: {SHEET} and activated", f"other: {SHEET}"):
            with self.subTest(failure=failure):
                result = {}
                parity.record_screen_events(result, [], [f"gpui: {SHEET}"] * 12 + [failure])
                self.assertEqual(result["screen_problem"], failure)
                self.assertEqual(len(result["blocked_sheet_requests"]), 12)

    def test_display_events_always_fail_even_when_the_text_matches(self):
        events = ["moved to another display", f"appkit: {SHEET}"]
        result = {"front_problem": "activation"}
        parity.record_screen_events(result, events, [f"appkit: {SHEET}"])
        self.assertEqual(result["screen_problem"], "; ".join(events))
        self.assertEqual(result["front_problem"], "activation")


if __name__ == "__main__":
    unittest.main()
