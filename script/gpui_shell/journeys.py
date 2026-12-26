"""The journeys of `script/regression/journeys` (`script/ui_journeys.py`) in the copy a scenario already runs, a step
each. The Mac (`parity.py`) reaches the copy's socket itself, Windows and Linux (`checks.py`) through their `Driver`,
whose system pointer can also do the journeys' presses and drags.
"""

from __future__ import annotations

import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import ui_journeys  # noqa: E402
from ui_journeys import Copy  # noqa: E402

STEP = "j-"
POINTER_STEP = "person-j-"
ROW_LOOKS = 5
FILES = {path.stem: path for path in sorted(ui_journeys.JOURNEYS.glob("*.ui")) if ui_journeys.shares_a_copy(path)}


def names(prefix: str = STEP) -> list[str]:
    return [prefix + name for name in FILES]


def let_go(copy: Copy) -> bool:
    """Whether there were any: unpins the scenario's pinned tabs and favorites, which `clear` cannot close: a journey
    names a tab by its title and wants just one of that name. A pinned tab that gets no row belongs to another Space
    (the scenario's import on Windows adds one), where no journey meets it."""
    elsewhere = vars(copy).setdefault("elsewhere", set())

    def pinned() -> list[str]:
        return [tab["id"] for tab in copy.json("tabs") or [] if tab["pinned"] and tab["id"] not in elsewhere]

    def has_row(tab: str) -> bool:
        # The sidebar may still be drawing what the last one's leaving changed.
        for _ in range(ROW_LOOKS):
            if f"browser.sidebar.tab.{tab}" in copy.call("ui", "snapshot", "--ids").stdout:
                return True
            time.sleep(0.3)
        return False

    before = pinned()
    for tab in before:
        copy.call("pin", tab)
    for tab in pinned() if before else []:
        if has_row(tab):
            copy.json("ui", "rclick", f"browser.sidebar.tab.{tab}")
            copy.json("ui", "click", "menuitem", "Remove Favorite")
        else:
            elsewhere.add(tab)
    return bool(before)


def play(copy: Copy, name: str, site: str, driver=None) -> str | None:
    """Plays one journey from a window without tabs; what went wrong, or None. The presses are `driver`'s system
    pointer's when it is given."""
    try:
        copy.clear()
        if let_go(copy):
            copy.clear()
        if driver is None:
            return ui_journeys.play(copy, FILES[name], site)
        return ui_journeys.play_with_pointer(copy, FILES[name], site, DriverPointer(driver, copy))
    except subprocess.TimeoutExpired:
        return "openarc did not answer"
    except RuntimeError as error:
        return str(error)


class DriverCopy(Copy):
    """The copy a driver runs, asked through the driver's host."""

    def __init__(self, driver):
        self.driver = driver

    def call(self, *arguments: str, stdin: str | None = None) -> subprocess.CompletedProcess:
        return self.driver.agent_call(*arguments, stdin=stdin)


class DriverPointer:
    """The system's pointer on a driver's host, pressing where `openarc ui click --where` says a control is. That
    place counts from its own window (a menu, Settings), the driver's points from the main window."""

    def __init__(self, driver, copy: Copy):
        self.driver = driver
        # Read once, before the journey opens anything: asking for a place closes an open menu, as a click would.
        self.main = copy.json("ui", "click", "browser.sidebar.toggle", "--where")

    def _at(self, place: dict) -> tuple[float, float]:
        return place["x"] + place["left"] - self.main["left"], place["y"] + place["top"] - self.main["top"]

    def click(self, place: dict, button: str = "left", count: int = 1) -> None:
        if count != 1:
            # Two presses, each sent to the host by itself, come too far apart.
            raise RuntimeError("the driver's pointer has no double click")
        self.driver.person_click(*self._at(place), self.main["scale"], button)

    def drag(self, start: dict, end: dict) -> None:
        self.driver.person_drag(self._at(start), self._at(end), self.main["scale"])
