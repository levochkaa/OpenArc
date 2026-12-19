#!/usr/bin/env python3
"""The gesture steps of checks.py on the Mac's GPUI shell (docs/desktop-compatibility.md): parity.py's GPUI copy on
the run's fixture, in the background, driven through its control file alone. The control file's `gesture` plays each
platform's scroll events into the window, so the steps need no trackpad, no pointer and no free Mac; the page's own
window is not looked at here, where the compositor places the page's view.

  script/gpui_shell/mac_gestures.py            run every gesture step; the report is
                                               ~/Library/Caches/OpenArcParity/mac-gestures
  script/gpui_shell/mac_gestures.py STEP...    run those steps only, in their order

Needs `script/gpui_shell/parity.py prepare APP` for the copy and the fixture.
"""

from __future__ import annotations

import sys

import parity
from checks import WORK, Driver, gesture_steps, run, wait


class Mac(Driver):
    name = "mac"
    report = WORK / "mac-gestures"

    def __init__(self) -> None:
        self.copy = parity.Copy("gpui")

    def start(self) -> None:
        copy = self.copy
        if not copy.app.exists():
            raise SystemExit("run `script/gpui_shell/parity.py prepare APP` first")
        self.log("Starting the GPUI copy on the fixture …")
        copy.stop()
        copy.reset_defaults()
        copy.restore_profile()
        copy.refresh_library()
        # The last run's answers go: the copy clears them only once it reads its control file, and a command sent
        # before that would take the old answer of its number.
        copy.control_path().with_suffix(".out").unlink(missing_ok=True)
        copy.launch()
        if not wait(lambda: bool(self.state().get("shown")), 40):
            raise RuntimeError(f"the copy shows no page; see {WORK / 'gpui.log'}")

    def stop(self) -> None:
        self.copy.stop()

    def command(self, line: str, timeout: float = 10) -> str:
        return self.copy.control(line, timeout)

    def shot(self, name: str) -> None:
        """No picture: the steps tell by the window's state and its frames, and a capture needs the window's id."""


if __name__ == "__main__":
    run(Mac(), set(sys.argv[1:]), gesture_steps)
