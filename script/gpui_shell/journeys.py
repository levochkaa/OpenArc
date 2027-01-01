"""The journeys of `script/regression/journeys` (`script/ui_journeys.py`) in the copy a scenario already runs, a step
each. The Mac (`parity.py`) reaches the copy's socket itself, Windows and Linux (`checks.py`) through their `Driver`,
whose system pointer can also do the journeys' presses and drags.
"""

from __future__ import annotations

import re
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import ui_journeys  # noqa: E402
from ui_journeys import Copy  # noqa: E402

STEP = "j-"
FIRST_SPACE = "default-space"
POINTER_STEP = "person-j-"
ROW_LOOKS = 5
# What only the system's own input does there, and the steps that give it. `openarc ui` presses inside the shell: a real
# window hears that a `--hold`en Control is up, and Windows asks the system for a shifted symbol's key and for where the
# pointer drags the sidebar's edge.
LEFT_OUT = {
    "windows": {
        "other-easel-objects-duplicate-delete-and-undo": "script/quick_tests.py, in memory: it copies and pastes, and "
                                                         "the laptop's clipboard is the person's",
        "shortcuts-tab-switcher": "switcher-from-page, switcher-chosen",
        "split-add-shows-empty-pane-with-command-bar": "split-alt-shift-equals (--split-keys)",
        "split-entry-points": "split-alt-shift-equals (--split-keys)",
        "window-sidebar-resize-follows-pointer": "person-sidebar-edge-widens, person-sidebar-edge-narrows",
        "window-sidebar-resize-handle-line-on-hover": "person-sidebar-edge-widens, person-sidebar-edge-narrows",
        "window-sidebar-resize-limits": "person-sidebar-edge-least, person-sidebar-edge-most, person-sidebar-edge-usual",
    },
    "linux": {"shortcuts-tab-switcher": "switcher-from-page, switcher-chosen"},
}
FILES = {path.stem: path for path in sorted(ui_journeys.JOURNEYS.glob("*.ui")) if ui_journeys.shares_a_copy(path)}


def names(prefix: str = STEP) -> list[str]:
    return [prefix + name for name in FILES]


def names_on(system: str) -> list[str]:
    """The journeys the plan has on that system, which need not be the one this runs on."""
    platforms = ui_journeys.planned()
    left_out = LEFT_OUT.get(system, ())
    return [name for name, path in FILES.items()
            if name not in left_out and ui_journeys.plays_here(path, platforms, system)]


def layout_as_new(state: dict, command) -> None:
    """The toolbar hidden and the sidebar shown, as a new copy has them, also after a journey that failed halfway.
    `state` is what the shell's control file says, `command` sends it a line."""
    if state.get("toolbar"):
        command("action openarc::ToggleSiteToolbar")
    # Under tabs along the top it only floats; `clear` brings it back.
    if not state.get("sidebar") and not state.get("top_tabs"):
        command("action openarc::ToggleSidebar")


def one_space(copy: Copy) -> None:
    """The first Space alone, without folders: neither the scenario's Spaces nor those a journey that failed halfway
    left."""
    for space in copy.json("spaces"):
        if space["id"] != FIRST_SPACE:
            # Shown, its button is among those the dock has room for.
            copy.call("space", "select", space["id"])
            copy.call("ui", "wait", "--settled")
            delete(copy, f"browser.sidebar.select-space.{space['id']}", "Delete Space")
    copy.call("space", "select", FIRST_SPACE)
    copy.call("ui", "wait", "--settled")
    # One at a time: a folder goes with those inside it.
    while folder := re.search(r"browser\.sidebar\.folder\.[\w-]+", copy.call("ui", "snapshot", "--ids").stdout):
        delete(copy, folder[0], "Delete")


def delete(copy: Copy, control: str, command: str) -> None:
    copy.json("ui", "rclick", control)
    copy.json("ui", "click", "menuitem", command)
    copy.call("ui", "wait", "--settled")
    # One with tabs asks first.
    if "browser.dialog" in copy.call("ui", "snapshot", "--ids").stdout:
        copy.json("ui", "click", "button", "Delete")
    copy.call("ui", "wait", control, "--gone")
    # "Deleted Space", with Undo.
    copy.call("ui", "wait", "browser.page-note", "--gone", "--ms", "8000")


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


def play(copy: Copy, name: str, site: str, driver=None, system: str | None = None) -> str | None:
    """Plays one journey from a window without tabs; what went wrong, or None. The presses are `driver`'s system
    pointer's when it is given. `system` is the copy's, when it runs on another machine."""
    try:
        copy.clear()
        one_space(copy)
        if let_go(copy):
            copy.clear()
        if driver is None:
            return ui_journeys.play(copy, FILES[name], site, system=system)
        return ui_journeys.play_with_pointer(copy, FILES[name], site, DriverPointer(driver, copy), system=system)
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
