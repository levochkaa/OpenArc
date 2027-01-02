"""The parity scenario on Windows and Linux (docs/gpui-parity.md): the GPUI shell on the Chrome engine, driven through
its control file (`OPENARC_SHELL_CONTROL`, `ui/window/control.rs`) with keys, text and clicks from the system as a
person's, each step checking what the window shows (the control file's `state`) and keeping a screenshot.
`linux_check.py` and `windows_check.py` give the platform's side (a `Driver`); the steps are the same.

The steps are the parity scenario's without the pointer's, then the Chrome engine's own: the pages sit in a hidden
Chrome browser, an unpacked extension's content script and popup see them as tabs, find in page counts, a page a
page opens keeps its opener, permission prompts answer the page, a sign-in is kept and filled, a download lands in
the run's folder, the built-in blocker stops an ad and a tracker, a sign-in's callback and an app's link go to the
shell, the Fullscreen API takes the window, a tab playing off screen gets a mini player, each renderer is named by
its tabs, and the renderers run sandboxed.
"""

from __future__ import annotations

from contextlib import closing, contextmanager, suppress
import json
import os
import re
import select
import shlex
import shutil
import signal
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Callable, NamedTuple

import desktop_scenes
import journeys
import scenes

HERE = Path(__file__).resolve().parent
WORK = Path.home() / "Library" / "Caches" / "OpenArcParity"
FIXTURE = WORK / "fixture" / "Session"
PAGES = HERE / "parity" / "pages"
EXTENSION = HERE.parent / "smoke_test" / "fixtures" / "extension"
EXTENSION_NAME = "OpenArc Smoke Test"
# An extension whose toolbar action opens its side panel (`chrome.sidePanel`), loaded beside the first; its key
# fixes its id.
SIDE_PANEL_EXTENSION = HERE / "parity" / "side-panel-extension"
# The stand-in for the Chrome Web Store (`--apps-gallery-url`), a host of its own: extensions run no scripts on the store.
STORE = "http://openarc-store.localhost:47731"
SIDE_PANEL_ID = "gkpffalogfklkkcclmgigohilpahcaec"
# A whole run plays in lanes side by side (`play_lanes`), each a process with its own copy of the shell. The number of
# this process's lane, 0 for a run in one copy.
LANE = int(os.environ.get("OPENARC_CHECK_LANE") or 0)
LANE_TAG = f"-{LANE}" if LANE else ""
# Whether no other copy plays beside this one, so the machine's pointer and front are its own to take.
ALONE = not LANE or os.environ.get("OPENARC_CHECK_ALONE") == "1"
USERNAME = "parity-user"
# A second sign-in for the same site.
OTHER_USERNAME = "parity-other"


def lane_token() -> str:
    """The run's token with the lane's number, which marks the lane's processes; none outside a lane."""
    run = os.environ.get("OPENARC_CHECK_RUN")
    return f"{run}{LANE_TAG}" if LANE and run else ""


def lane_report(report: Path) -> Path:
    """Where a lane reports, until `play_lanes` brings the lanes together."""
    return report / "lanes" / str(LANE) if LANE else report


class Connection:
    """A helper that stays for the run and answers JSON lines (`host_shell.py`, `windows_check.ps1 serve`)."""

    def __init__(self, command: list[str]) -> None:
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                                        encoding="utf-8", errors="replace")

    def ask(self, request: dict, timeout: float) -> dict:
        self.send(json.dumps(request))
        return self.answer(timeout)

    def send(self, line: str) -> None:
        try:
            print(line, file=self.process.stdin, flush=True)
        except (BrokenPipeError, ValueError) as error:
            raise RuntimeError("the host's helper is gone") from error

    def answer(self, timeout: float) -> dict:
        line = ""
        if select.select([self.process.stdout], [], [], timeout)[0]:
            line = self.process.stdout.readline()
        if not line:
            # A late answer must not pass for the next request's.
            self.close()
            raise RuntimeError("the host's helper did not answer")
        answer = json.loads(line)
        if "error" in answer:
            raise RuntimeError(f"the host's helper: {answer['error']}")
        return answer

    def close(self) -> None:
        with suppress(OSError):
            self.process.stdin.close()
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.process.stdout.close()


# The control file's commands that press a control in the window.
PRESSES = ("press-", "permission ", "password ", "password-row ", "dialog-press ", "page-note-press", "whats-new-press")


class Driver:
    """A platform's side: the control file, input, screenshots and what only the system can tell."""

    name = ""
    # The engine the run's pages open on: `chrome`, or `webkit` for the system's web view (`--engine=webkit`).
    engine = "chrome"
    report: Path
    # The fixture pages' site, and the same pages at 127.0.0.1, which the extension's content script matches.
    site = ""
    local_site = ""
    switching_engines = False
    # What marks the run's processes on the host.
    token = ""
    # How many lanes a whole run plays in.
    lanes = 1
    # Steps only one lane plays, as they need what the machine has once: the chat's sign-in answers on a port of its own.
    one_lane_steps = frozenset({"chat-signed-in"})
    # Steps that play in one copy after the lanes, as another copy's windows would get in their way.
    alone_steps: frozenset[str] = frozenset()

    @contextmanager
    def session_fixture(self, fixture: Path):
        """Google can append a new ?zx= timestamp on load, including in a background tab.
        Use a stable local starter page only in a private copy for engine switches. Keep
        every tab and compare every URL exactly, just like an actual restored session.
        """
        if not self.switching_engines:
            yield fixture
            return
        with tempfile.TemporaryDirectory() as folder:
            copy = shutil.copytree(fixture, Path(folder) / "Session")
            with closing(sqlite3.connect(copy / "OpenArc.sqlite")) as db, db:
                db.execute("UPDATE browser_tabs SET url_string = ? "
                           "WHERE placement = 'temporary' AND url_string = 'https://www.google.com/' "
                           "AND page_title = 'Google'", (f"http://{self.site}/engine-starter.html",))
            yield copy

    def start(self) -> None:
        raise NotImplementedError

    def start_shared(self) -> None:
        """What a run in lanes starts once for all of them; `stop` ends it."""
        raise NotImplementedError

    def restart_with_preferences(self) -> None:
        """Keep this run's session and services, launching without a forced engine."""
        raise NotImplementedError

    def stop(self) -> list[str] | None:
        pass

    control_file: str
    control_host: str
    control_process: subprocess.Popen | None = None

    def close_control(self) -> None:
        process = self.control_process
        self.control_process = None
        if process is not None:
            with suppress(BrokenPipeError):
                process.stdin.close()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
            process.stdout.close()

    def rest(self, most: float) -> None:
        """Waits for what was just done to come to rest on the screen, `most` seconds at the longest: for what a step
        does next, where nothing the window reports tells that it can."""
        time.sleep(most)

    def shot(self, name: str) -> None:
        """Takes the step's picture. It may reach the report later: `collect` waits for it."""
        raise NotImplementedError

    def collect(self) -> dict[str, str]:
        """Brings the pictures still on the host into the report; what is wrong with those that did not come."""
        return {}

    def screen_picture(self, name: str) -> Path | None:
        """A picture of the window as the screen shows it, with what shows through its clear parts, kept in the
        report as `<name>.png`; None when none could be taken."""
        self.shot(name)
        picture = self.report / f"{name}.png"
        return picture if picture.is_file() else None

    def picture_origin(self) -> tuple[int, int]:
        """Where the window's content begins in `screen_picture`'s picture, in its pixels."""
        raise NotImplementedError

    def take_keyboard(self) -> None:
        """A click on the sidebar's empty end takes the keyboard from the page, as a person's click does."""
        raise NotImplementedError

    def type_text(self, text: str) -> None:
        raise NotImplementedError

    def key(self, name: str) -> None:
        """`ctrl+a`, `Return` or `Escape`."""
        raise NotImplementedError

    def page_shortcut(self, x: float, y: float, name: str) -> None:
        """A click on the page at that fraction of the window, then a key as `key` names it, as a person presses
        them there (where the platform's posted input goes to the shell's window instead of the page)."""
        self.click_page(x, y)
        time.sleep(0.8)
        self.key(name)

    def release_front(self) -> None:
        """Puts back the window that was in front before `page_shortcut` brought the shell's forward, where it did."""

    def click_page(self, x: float, y: float) -> None:
        """A click at that fraction of the window, over the page."""
        raise NotImplementedError

    def click_point(self, x: float, y: float, scale: float) -> None:
        """A click at a point of the window (its points from the top left; `scale` pixels a point)."""
        raise NotImplementedError

    def right_click_page(self, x: float, y: float) -> None:
        """A right click at that fraction of the window, over the page."""
        raise NotImplementedError

    # A person's pointer: the system's own, so the system hit-tests the window for every move and press (a drag area
    # there moves the window, a page's own window takes the pointer), which a click posted to the window skips.
    def person_click(self, x: float, y: float, scale: float, button: str = "left") -> None:
        """A click of the system's pointer at a point of the window (its points from the top left; `scale` pixels a
        point), `left` or `right`. The pointer stays there."""
        raise NotImplementedError

    def person_move(self, x: float, y: float, scale: float) -> None:
        """Moves the system's pointer to a point of the window, as a hand does."""
        raise NotImplementedError

    def person_move_page(self, x: float, y: float) -> None:
        """Moves the system's pointer to that fraction of the window, over the page."""
        raise NotImplementedError

    def person_drag(self, start: tuple[float, float], end: tuple[float, float], scale: float) -> None:
        """A press of the system's pointer at `start`, the pointer moved to `end` while held, and the release
        (points, as above)."""
        raise NotImplementedError

    def window_origin(self) -> tuple[int, int]:
        """Where the shell's window is on the screen, in pixels."""
        raise NotImplementedError

    def closes_windows(self) -> bool:
        """Whether the shell's other windows have a title bar with a close button here (`person_close_window`)."""
        return False

    def draws_title_strip(self) -> bool:
        """Whether the browser window draws its own title strip, with the app's button."""
        return False

    def frames_popups(self) -> bool:
        """Whether the system frames a pop-up window here unless the shell takes the frame off."""
        return False

    def popup_problems(self) -> list[str]:
        """What is wrong with the open pop-up, whose window is clear or acrylic: none open, or a system frame."""
        raise NotImplementedError

    def person_close_window(self, title: str) -> None:
        """A click of the system's pointer on the close button of the window with this title."""
        raise NotImplementedError

    def window_titled(self, title: str) -> bool:
        """Whether a window of the shell with this title shows."""
        raise NotImplementedError

    def moves_windows(self) -> bool:
        """Whether a drag can move the shell's window here: not on a display without a window manager."""
        return True

    def right_click_point(self, x: float, y: float, scale: float) -> None:
        """A right click at a point of the window (its points from the top left; `scale` pixels a point)."""
        raise NotImplementedError

    def drag_point(self, start: tuple[float, float], end: tuple[float, float], scale: float) -> None:
        """A press at `start`, the pointer moved to `end` while held, and the release there (points, as above)."""
        raise NotImplementedError

    def control_tab(self) -> None:
        """Control-Tab, Control let go after it, into whatever has the keyboard."""
        raise NotImplementedError

    def hover_page(self, x: float, y: float) -> None:
        """The pointer moved to that fraction of the window, over the page."""
        raise NotImplementedError

    def control_tab_held(self) -> None:
        """Control-Tab with Control kept down (where the platform's input can hold it; else as `control_tab`)."""
        self.control_tab()

    def release_control(self) -> None:
        """Control let go after `control_tab_held`."""

    def hidden_browser(self) -> list[str]:
        """Problems with the hidden browser: Chrome's window that holds the pages exists and never shows."""
        raise NotImplementedError

    def sandbox(self) -> list[str]:
        """Problems with the renderers' sandbox."""
        raise NotImplementedError

    def system_notification(self, title: str, image: bool = True) -> list[str]:
        """Problems with the system's own notification titled `title`, which the shell posted: Windows' toast history
        for the app id, the notification calls on Linux's session bus; `image` when it shows a site's icon."""
        return []

    def downloaded(self, path: str) -> bool:
        """Whether the file is on disk in the run's download folder."""
        raise NotImplementedError

    def system_opened(self) -> list[str]:
        """The files the shell asked the system to open, a line each (`OPENARC_SYSTEM_OPEN_LOG`)."""
        raise NotImplementedError

    def system_dialog(self, title: str) -> bool:
        """Whether a window of the system's with this title shows, as the print dialog."""
        raise NotImplementedError

    def window_shot(self, title: str, name: str) -> None:
        """A picture of the shell's window with this title (Settings, a dialog), beside the step's own; the whole
        screen where `shot` takes it."""
        self.shot(name)

    def pip_shot(self, name: str, problems: list[str]) -> list[str]:
        """Linux already captures the video with the step. Windows needs a separate picture."""
        return problems

    def system_dialog_shot(self, title: str, name: str) -> None:
        """A screenshot of the system's window with this title, into the report."""
        raise NotImplementedError

    def tools_windows_shown(self) -> list[str]:
        """The titles of Developer Tools windows on screen as windows of their own, where the platform can tell
        (Linux: top-level windows; on Windows tools handed over show with an empty region until docked, which the
        window list does not tell apart)."""
        return []

    def close_system_dialog(self, title: str) -> None:
        """Closes the system's window with this title, as its Cancel does."""
        raise NotImplementedError

    def refuse_listening(self) -> None:
        """Closes the system's question whether the shell may take connections from the network, if it asked."""

    def upload_file(self) -> str:
        """A small file on the machine the shell runs on, for file inputs: its path."""
        raise NotImplementedError

    def printed_pdf(self) -> bool:
        """Whether a print of a page (a PDF) is in the run's download folder."""
        raise NotImplementedError

    def chat_callback(self, target: str) -> None:
        """Sends OpenAI's redirect for `target` to the shell's sign-in listener, as the sign-in tab would."""
        raise NotImplementedError

    downloads_folder = ""

    # The control file: one command a line, each answer numbered as its line.
    sent = 0

    def agent_command(self, arguments: str, session: str = "parity-check") -> list[str]:
        """The command that runs the shell's `openarc` command line with `arguments` against the run's agent socket. An
        agent's session closes only its own tabs; without one (an empty name) it does as the person."""
        raise NotImplementedError

    def agent_call(self, *arguments: str, stdin: str | None = None) -> subprocess.CompletedProcess:
        """`openarc` with these arguments and this input, as `journeys` asks the copy."""
        return subprocess.run(self.agent_command(shlex.join(arguments), session=""), input=stdin or "", capture_output=True,
                              text=True, encoding="utf-8", errors="replace", timeout=60)

    def agent_cli(self, arguments: str, timeout: float = 60) -> str:
        """`openarc <arguments>`: what it printed, its errors after."""
        result = subprocess.run(self.agent_command(arguments), capture_output=True, text=True, errors="replace",
                                timeout=timeout)
        return result.stdout + result.stderr

    def agent_cli_start(self, arguments: str) -> subprocess.Popen:
        """`openarc <arguments>` left running, as a request that waits for the person's answer does."""
        return subprocess.Popen(self.agent_command(arguments), stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True, errors="replace")

    def data_file(self, name: str) -> tuple[str, str]:
        """A file in the run's data folder: its path as the shell names it, and as the host's shell (`host_file`)
        reads it."""
        raise NotImplementedError

    def host_file_head(self, path: str) -> str:
        """The size of the file at `path` (a `data_file`'s second path) and its first bytes, as `<size> <hex>`."""
        raise NotImplementedError

    def close_app_window(self, title: str) -> None:
        """Closes the window of an installed site's app, which runs in a process of its own."""
        raise NotImplementedError

    def import_fixture(self, files: dict[str, str]) -> str:
        """Writes `files` (paths under a fresh home of fixtures, `/` between folders) and gives that home as the shell
        names it, for the control file's `import`."""
        raise NotImplementedError

    def command(self, line: str, timeout: float = 10) -> str:
        # Opening two SSH sessions per command outlasts the five-second Undo and Show buttons.
        if self.control_process is None:
            source = (HERE / "check_control.py").read_text()
            command = shlex.join(["python3", "-u", "-c", source, self.control_file])
            self.control_process = subprocess.Popen(["ssh", self.control_host, command], stdin=subprocess.PIPE,
                                                    stdout=subprocess.PIPE, text=True)
        process = self.control_process
        self.sent += 1
        print(json.dumps([self.sent, line, timeout]), file=process.stdin, flush=True)
        if not select.select([process.stdout], [], [], timeout + 5)[0]:
            self.close_control()
            raise RuntimeError("control connection timed out")
        response = process.stdout.readline()
        if not response:
            raise RuntimeError("control connection closed")
        answer = json.loads(response)
        if answer is None:
            raise RuntimeError(f"no answer to {line}")
        # A press the shell refused: what the step waits for cannot come.
        if answer.startswith("error:") and line.startswith(PRESSES):
            raise RuntimeError(f"{line}: {answer}")
        return answer

    def state(self) -> dict:
        try:
            return json.loads(self.command("state", timeout=8))
        except (RuntimeError, json.JSONDecodeError):
            return {}

    def log(self, message: str) -> None:
        # In one write: the lanes print to one place.
        sys.stdout.write(f"[{self.name}{LANE_TAG}] {message}\n")
        sys.stdout.flush()


# How long apart two looks at a condition are.
POLL = 0.05


def wait(condition: Callable[[], bool], seconds: float) -> bool:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if condition():
            return True
        time.sleep(POLL)
    return False


def expect(state: dict, **wanted) -> list[str]:
    problems = []
    for name, value in wanted.items():
        have = state.get(name)
        if callable(value):
            if not value(have):
                problems.append(f"{name} is {have!r}")
        elif have != value:
            problems.append(f"{name} is {have!r}, not {value!r}")
    return problems


def titles(state: dict) -> list[str]:
    """Every tab title the window lists, and the shown one."""
    rows = [state.get("shown") or ""] + list(state.get("favorites") or []) + list(state.get("tabs") or [])
    return rows + [row for row in state.get("pinned") or [] if isinstance(row, str)]


# A step: its name, what it does, and what the window then shows (a dict for `expect`, or a function of the state
# that returns problems).
Step = tuple[str, Callable[[], object], object]


def document_download(driver: Driver, open_location, name: str) -> Step:
    """Check the new PDF, even when an earlier engine downloaded the same document."""
    previous = set()

    def start():
        previous.clear()
        previous.update(driver.state().get("download_items") or [])
        open_location(f"{driver.site}/download-document.html")()

    def downloaded(state: dict) -> list[str]:
        for item in state.get("download_items") or []:
            match = re.fullmatch(r"(paper(?: \(\d+\))?\.pdf) (\S+) (.+)", item)
            if not match or item in previous:
                continue
            filename, status, path = match.groups()
            if status != "Complete":
                return [f"{filename} is {status}"]
            folder = driver.downloads_folder.replace("\\", "/").rstrip("/")
            if path.replace("\\", "/") != f"{folder}/{filename}":
                return [f"{filename} went to {path}, not {driver.downloads_folder}"]
            return [] if driver.downloaded(path) else [f"{path} is not on disk"]
        return [f"no new paper.pdf among {state.get('download_items')!r}"]

    return name, start, downloaded


def scenario(driver: Driver) -> list[Step]:
    press = lambda line: lambda: driver.command(line)  # noqa: E731

    def open_location(address: str):
        def run():
            driver.take_keyboard()
            driver.command("action openarc::OpenLocation")
            wait(lambda: driver.state().get("command_bar") is True, 5)
            driver.rest(1.0)
            driver.key("ctrl+a")
            driver.type_text(address)
            driver.key("Return")
            # The page that shows answers the step's condition only once it is the one asked for.
            place = address.split("://")[-1].rstrip("/")
            wait(lambda: place in (driver.state().get("url") or ""), 3)
        return run

    def find(text: str):
        def run():
            driver.take_keyboard()
            driver.command("action openarc::FindInPage")
            wait(lambda: driver.state().get("find_bar") is True, 5)
            driver.rest(1.0)
            driver.type_text(text)
        return run

    def rename(title: str):
        def run():
            # The title's field keeps the keyboard only in the window that has it.
            driver.take_keyboard()
            driver.command(f"press-tab {title}")
        return run

    def command_bar():
        driver.take_keyboard()
        driver.command("action openarc::NewTab")

    def open_location_from_field():
        driver.command("action openarc::OpenLocation")
        # Past the moment the rename ends, when the page could take the keyboard and close the bar.
        driver.rest(1.0)

    site = driver.site
    return [
        ("window", lambda: None, dict(shown=lambda title: bool(title), sidebar=True)),
        ("favorite-select", press("press-tab Red"), dict(shown="Red")),
        ("select-pinned", press("press-tab Green"), dict(shown="Green")),
        ("select-temporary", press("press-tab Orange"), dict(shown="Orange")),
        ("rename-select", press("press-tab Violet"), dict(shown="Violet")),
        # A press on the tab shown renames it in its row. Ctrl+S from the title's field hides the sidebar and the
        # field with it: the rename ends, and the window's shortcuts still work (Ctrl+S brings the sidebar back).
        ("rename-open", rename("Violet"), dict(renaming="Violet")),
        ("rename-sidebar-hide", lambda: driver.key("ctrl+s"), dict(sidebar=False, renaming=None)),
        ("rename-sidebar-show", lambda: driver.key("ctrl+s"), dict(sidebar=True, renaming=None)),
        # The command bar opened from a title's field ends the rename and keeps the keyboard.
        ("rename-again", rename("Violet"), dict(renaming="Violet")),
        ("rename-command-bar", open_location_from_field, dict(command_bar=True, renaming=None)),
        ("rename-command-bar-closed", lambda: driver.key("Escape"), dict(command_bar=False, renaming=None)),
        ("command-bar", command_bar, dict(command_bar=True)),
        ("command-bar-typed", lambda: driver.type_text("47731"), dict(command_bar=True)),
        ("command-bar-closed", lambda: driver.key("Escape"), dict(command_bar=False)),
        ("pinned-away", press("press-tab Blue"), dict(shown="Blue")),
        ("pinned-away-loaded", open_location(f"{site}/violet.html"),
         dict(url=lambda url: url.endswith("/violet.html"), command_bar=False)),
        ("folder-collapse", press("press-folder Untitled"), dict(pinned=lambda rows: "Untitled (closed)" in rows)),
        ("folder-expand", press("press-folder Untitled"), dict(pinned=lambda rows: "Untitled (open)" in rows)),
        ("pinned-collapse", press("press-space-header"), dict(pinned_collapsed=True)),
        ("pinned-expand", press("press-space-header"), dict(pinned_collapsed=False)),
        ("select-article", press("press-tab A Long Article"), dict(shown=lambda title: title.startswith("A Long"))),
        ("reload", press("action openarc::Reload"), dict(shown=lambda title: title.startswith("A Long"))),
        # The window's shortcuts reach the shell from a page that has the keyboard.
        ("page-shortcut", lambda: driver.page_shortcut(0.6, 0.5, "ctrl+t"), dict(command_bar=True)),
        ("page-shortcut-closed", lambda: (driver.key("Escape"), driver.release_front()), dict(command_bar=False)),
        ("slow-loading", open_location(f"{site}/slow.html"), dict(url=lambda url: url.endswith("/slow.html"))),
        ("find-typed", find("lorem"), dict(find_bar=True)),
        ("find-closed", lambda: driver.key("Escape"), dict(find_bar=False)),
        ("sidebar-hide", press("action openarc::ToggleSidebar"), dict(sidebar=False)),
        ("sidebar-show", press("action openarc::ToggleSidebar"), dict(sidebar=True)),
        # After an update (a launch after 0.5.11): the "See what's new" card above the dock; its press opens the
        # release notes at this version's anchor in a new tab and takes the card away.
        ("whats-new-card", press("whats-new-launch 0.5.11"), dict(whats_new=lambda version: bool(version))),
        # The site answers /releases with a redirect to /releases/, which keeps the anchor.
        ("whats-new-opened", press("whats-new-press"),
         dict(whats_new=None,
              url=lambda url: re.fullmatch(r"https://openarcbrowser\.app/releases/?#\d+(\.\d+)*", url or "") is not None)),
        ("next-space", press("action openarc::NextSpace"), dict(space="Work", shown="Gray")),
        ("previous-space", press("action openarc::PreviousSpace"), dict(space=lambda title: title != "Work")),
        ("next-tab", press("action openarc::NextTab"), dict(shown=lambda title: bool(title))),
        ("close-tab", press("action openarc::CloseTab"), dict(shown=lambda title: title is not None)),
        ("audio-playing", open_location(f"{site}/audio.html"), dict(url=lambda url: url.endswith("/audio.html"))),
        ("downloads", press("action openarc::ViewDownloads"), dict(downloads=lambda count: count is not None)),
        # The Library takes the sidebar's place on its Downloads, then leaves and comes back on the section used last.
        ("library-closed", press("action openarc::ViewLibrary"), dict(library=None)),
        ("library-open", press("action openarc::ViewLibrary"), dict(library="Downloads")),
        ("library-spaces", press("action openarc::ManageSpaces"), dict(library="Spaces")),
        ("library-left", press("action openarc::ViewLibrary"), dict(library=None, sidebar=True)),
        *gesture_steps(driver),
        *floating_panel_steps(driver, open_location),
        *split_ring_steps(driver),
        *person_steps(driver, open_location),
        *unsaved_close_steps(driver),
        *small_gaps_steps(driver, open_location),
        *engine_steps(driver, open_location, find),
        *input_method_steps(driver, open_location),
        *capture_steps(driver, open_location),
        *manual_pip_steps(driver, open_location),
        *pip_controls_steps(driver, open_location),
        *agent_steps(driver),
        *import_steps(driver),
        *sealed_import_steps(driver, open_location),
        *web_app_steps(driver, open_location),
        *profile_steps(driver, open_location),
        *easel_steps(driver),
        *(ladybird_steps(driver, open_location, find) if getattr(driver, "ladybird", False) else []),
        # Settings ▸ Max before the sign-in: the note and Sign in with OpenAI in place of the switches' warning.
        ("max-settings-signed-out", lambda: (driver.command("settings max"), driver.rest(2)),
         dict(max=lambda value: (value or {}).get("available") is False)),
        ("max-settings-closed", lambda: (driver.command("settings-close"), driver.rest(1)), dict(sidebar=True)),
        # Every Settings pane, captured for its symbols and pictures; Accounts shows only with the hosted service.
        *[(f"settings-{pane}", lambda pane=pane: (driver.command(f"settings {pane}"), driver.rest(2)), lambda state: [])
          for pane in ["accounts", "general", "appearance", "tabs", "search", "links", "profiles", "passwords", "privacy",
                       "max", "chat", "plugins", "shortcuts", "advanced"]],
        ("settings-panes-closed", lambda: (driver.command("settings-close"), driver.rest(1)), dict(sidebar=True)),
        *chat_steps(driver),
        *max_steps(driver),
        *sheet_steps(driver, open_location),
        # Last: each closes the tabs the scenario opened.
        *journey_steps(driver),
    ]


# A trackpad's two-finger gestures, played through the control file's `gesture` (`ui/window/gesture_check.rs`): a
# script cannot make a precision touchpad's scroll on Windows. A step of a gesture is `s<dx>,<dy>` its start,
# `m<dx>,<dy>` a move, `e` its end, `c` a cancel, `l<dx>,<dy>` a mouse wheel's lines or `w<ms>` a wait, 16 ms apart.
# Over the Space's pages in the sidebar, and over the Library's list once it shows.
GESTURE_SIDEBAR = (110, 400)
GESTURE_LIBRARY = (300, 400)
# The Library's width on a list (`library::WIDTH`).
LIBRARY_WIDTH = 417.


def gesture_moves(dx: float, dy: float, count: int) -> str:
    return " ".join([f"m{dx:g},{dy:g}"] * count)


def gesture_inertia(dx: float, dy: float = 0.) -> str:
    """What follows the fingers' lift: moves that die out, and nothing after them."""
    return " ".join(f"m{dx * part:g},{dy * part:g}" for part in (.8, .65, .5, .38, .28, .2, .14, .08, .04, .02))


def gesture_swipe(dx: float, order: str = "windows", inertia: bool = True) -> str:
    """A quick sideways swipe of about a hundred points of the pages' travel, let go moving. Windows (Direct
    Manipulation) starts with a delta and ends as the fingers lift; the Mac starts without one, twice when the
    fingers rested first, and its momentum ends in a move of nothing."""
    if order == "mac":
        tail = f" {gesture_inertia(dx)} m0,0" if inertia else ""
        return f"s0,0 s0,0 {gesture_moves(dx, 0, 6)} e{tail}"
    tail = f" {gesture_inertia(dx)}" if inertia else ""
    return f"s{dx / 2:g},0 {gesture_moves(dx, 0, 6)} e{tail}"


def gesture_drag(dx: float, count: int = 60) -> str:
    """The fingers moving slowly, a second of it, held a moment and lifted at rest: no inertia follows."""
    return f"s{dx / 4:g},0 {gesture_moves(dx, 0, count)} w500 e"


def trace_frames(answer: str) -> list[dict]:
    """The control file's `trace`: a frame drawn and where the page's own window stood after it."""
    frames = []
    for row in answer.split("; "):
        parts = row.split()
        if len(parts) != 8:
            continue
        at, shown, moving, edge, left, width = (float(part) for part in parts[:6])
        placed = None if parts[6] == "-" else (float(parts[6]), float(parts[7]))
        frames.append(dict(at=at, shown=shown, moving=moving == 1, edge=edge, left=left, width=width, placed=placed))
    return frames


def trace_summary(frames: list[dict]) -> dict:
    """How far the page's window stood from where the frame put the page, over a motion's frames."""
    placed = [frame for frame in frames if frame["placed"]]
    gaps = [abs(frame["placed"][0] - frame["left"]) for frame in placed]
    # How long a frame of the motion took: the middle one of the times between frames, the still ones left out.
    between = sorted(later["at"] - frame["at"] for frame, later in zip(frames, frames[1:])
                     if later["at"] - frame["at"] < 100)
    return dict(frames=len(frames), placed=len(placed), spring=sum(frame["moving"] for frame in frames),
                apart=sum(gap > 1.5 for gap in gaps), worst=round(max(gaps, default=0.), 1),
                frame_ms=round(between[len(between) // 2], 1) if between else None,
                # Each width the page took is a layout by its engine.
                widths=len({round(frame["width"]) for frame in frames}),
                span=round(frames[-1]["at"] - frames[0]["at"]) if frames else 0)


def gesture_steps(driver: Driver) -> list[Step]:
    """The swipe into the Library and back, between Spaces and past a list's end, as each platform delivers it, and
    the page staying at the Library's edge through each: the page is a window of its own on Windows and Linux, moved
    apart from what the shell draws."""
    traces: dict[str, list[dict]] = {}

    def settle(seconds: float = 8) -> dict:
        """Waits until nothing plays or moves, then for a swipe without an end to count as let go."""
        def still() -> bool:
            state = driver.state()
            return not (state.get("gesture_playing") or state.get("library_moving") or state.get("pager_moving"))
        time.sleep(0.1)
        wait(still, seconds)
        # The app's own time for it.
        time.sleep(0.7)
        return driver.state()

    def keep_trace(name: str) -> None:
        """Ends the trace and keeps its frames in the report: `trace-<name>.txt`, and its numbers in
        `gestures.json`."""
        frames = trace_frames(driver.command("trace", timeout=20))
        traces[name] = frames
        driver.report.mkdir(parents=True, exist_ok=True)
        def placed(frame: dict) -> str:
            return "{} wide {}".format(*frame["placed"]) if frame["placed"] else "-"

        rows = [f"{f['at']:.0f} ms  shown {f['shown']:.3f}  spring {int(f['moving'])}  library edge "
                f"{f['edge']:.1f}  page {f['left']:.1f} wide {f['width']:.1f}  placed {placed(f)}" for f in frames]
        (driver.report / f"trace-{name}.txt").write_text("\n".join(rows) + "\n")
        summaries = driver.report / "gestures.json"
        kept = json.loads(summaries.read_text()) if summaries.is_file() else {}
        kept[name] = trace_summary(frames)
        summaries.write_text(json.dumps(kept, indent=1))
        driver.log(f"{name}: {kept[name]}")

    def play(place: tuple[int, int], steps: str, traced: str | None = None):
        def run():
            if traced:
                driver.command("trace start")
            answer = driver.command(f"gesture {place[0]} {place[1]} {steps}")
            if answer != "ok":
                raise RuntimeError(answer)
            settle()
            if traced:
                keep_trace(traced)
        return run

    def pressed(line: str, traced: str | None = None):
        def run():
            if traced:
                driver.command("trace start")
            driver.command(line)
            settle()
            if traced:
                keep_trace(traced)
        return run

    def record(place: tuple[int, int], steps: str):
        def run():
            driver.command("gesture-record start")
            play(place, steps)()
            traces["record"] = driver.command("gesture-record")
        return run

    def recorded(state: dict) -> list[str]:
        """The record names the place and each event in its order; the waits between them depend on the run."""
        place, _, steps = str(traces.get("record", "")).partition(" ")
        y, _, steps = steps.partition(" ")
        events = [step for step in steps.split() if not step.startswith("w")]
        wanted = ["s8.0,0.0", "m-5.0,0.0", "m-5.0,0.0", "m2.0,0.0", "e0.0,0.0", "m-2.0,0.0"]
        problems = [] if (place, y) == tuple(map(str, GESTURE_SIDEBAR)) and events == wanted else [
            f"recorded {traces.get('record')!r}"]
        return problems + closed()(state)

    def at_rest(state: dict) -> list[str]:
        """Nothing a gesture began is still under way."""
        return expect(state, gesture_playing=False, library_swipe=None, pager_swipe=False, library_pull=False,
                      library_moving=False, pager_moving=False, list_stretch=0)

    def page_placed(state: dict) -> list[str]:
        """The page's own window stands where the window laid the page out."""
        frame, left = state.get("page_frame"), state.get("page_left")
        if frame is None or left is None:
            return []
        return [] if abs(frame[0] - left) <= 1.5 else [f"the page stands at {frame[0]}, laid out at {left}"]

    def opened(section: str, traced: str | None = None, spring: bool = True):
        def check(state: dict) -> list[str]:
            problems = expect(state, library=section, library_shown=1) + at_rest(state) + page_placed(state)
            return problems + (followed(traced, spring) if traced else [])
        return check

    def closed(traced: str | None = None, spring: bool = True, space=lambda title: title != "Work"):
        def check(state: dict) -> list[str]:
            problems = expect(state, library=None, library_shown=0, sidebar=True, space=space, pager=0)
            problems += at_rest(state) + page_placed(state)
            return problems + (followed(traced, spring) if traced else [])
        return check

    def held(state: dict) -> list[str]:
        problems = expect(state, library=None, pager_swipe=True, library_pull=True, library_moving=False,
                          library_shown=lambda shown: shown is not None and 0.25 < shown < 0.35)
        return problems + page_placed(state)

    def followed(name: str, spring: bool) -> list[str]:
        """Every frame of the motion left the page's window where it put the page, and after the fingers let go
        the Library went on its spring: a frame that jumps to the end has no spring left to draw."""
        frames = traces.get(name) or []
        if len(frames) < 4:
            return [f"{name}: {len(frames)} frames recorded"]
        problems = []
        apart = [frame for frame in frames if frame["placed"] and abs(frame["placed"][0] - frame["left"]) > 1.5]
        for frame in apart[:3]:
            problems.append(f"{name}: at {frame['at']:.0f} ms (shown {frame['shown']:.2f}) the page stood at "
                            f"{frame['placed'][0]}, laid out at {frame['left']}")
        if len(apart) > 3:
            problems.append(f"{name}: {len(apart)} of {len(frames)} frames apart")
        if spring and sum(frame["moving"] for frame in frames) < 3:
            problems.append(f"{name}: the spring drew {sum(frame['moving'] for frame in frames)} frames")
        return problems

    def show_library(section: str) -> None:
        answer = driver.command(f"library {section}")
        if answer != "ok":
            raise RuntimeError(answer)
        settle()

    def first_space():
        show_library("close")
        # A second Space to swipe to, where the run's profile has none.
        if driver.command("select-space Work") != "ok":
            driver.command("new-space Work")
        driver.command("select-space #0")
        driver.rest(1.2)
        # The swipe opens the section used last: Downloads, a list as wide as the Library is.
        show_library("downloads")
        show_library("close")

    def more_spaces():
        for title in ("Gesture One", "Gesture Two"):
            driver.command(f"new-space {title}")
            driver.rest(0.8)
        driver.command("select-space #0")
        driver.rest(1.2)

    def fewer_spaces():
        for title in ("Gesture One", "Gesture Two"):
            driver.command(f"delete-space {title}")
            driver.rest(0.8)
        show_library("downloads")
        show_library("close")

    def list_at_rest(state: dict) -> list[str]:
        return at_rest(state) + expect(state, library=None, list_offset=0, space=lambda title: title != "Work")
    def far_edge_still(name: str, shown: bool):
        """The sidebar slid, and the page's edge across from it stood where it was in every frame, as did what the
        bars keep at that edge."""
        def check(state: dict) -> list[str]:
            frames = traces.get(name) or []
            problems = expect(state, sidebar=shown) + page_placed(state) + followed(name, spring=False)
            if len({round(frame["left"]) for frame in frames}) < 4:
                problems.append(f"{name}: the page's edge beside the sidebar did not slide")
            edges = [frame["left"] + frame["width"] for frame in frames]
            if edges and max(edges) - min(edges) > 1:
                problems.append(f"{name}: the page's far edge moved between {min(edges)} and {max(edges)}")
            return problems
        return check

    sidebar, library = GESTURE_SIDEBAR, GESTURE_LIBRARY
    return [
        ("gesture-ready", first_space, closed()),
        ("gesture-sidebar-hide", pressed("action openarc::ToggleSidebar", "gesture-sidebar-hide"),
         far_edge_still("gesture-sidebar-hide", shown=False)),
        ("gesture-sidebar-show", pressed("action openarc::ToggleSidebar", "gesture-sidebar-show"),
         far_edge_still("gesture-sidebar-show", shown=True)),
        # Windows: the end comes as the fingers lift and the inertia after it, going the way the swipe went. It
        # starts no swipe of its own and leaves the spring the lift started alone.
        ("gesture-open", play(sidebar, gesture_swipe(48), "gesture-open"), opened("Downloads", "gesture-open")),
        ("gesture-close", play(library, gesture_swipe(-48), "gesture-close"), closed("gesture-close")),
        # Slowly all the way in and lifted at rest: the sidebar leaves the window under the fingers, and the
        # gesture still ends. Then slowly back from under a pointer the Library moves away from.
        ("gesture-slow-open", play(sidebar, gesture_drag(16), "gesture-slow-open"),
         opened("Downloads", "gesture-slow-open", spring=False)),
        ("gesture-slow-close", play(library, gesture_drag(-16), "gesture-slow-close"),
         closed("gesture-slow-close", spring=False)),
        # Pulled part of the way and let go at rest: back to the sidebar.
        ("gesture-part-open", play(sidebar, gesture_drag(8, 30)), closed()),
        # Held part of the way in, the fingers at rest on the trackpad: the Library waits where they left it, the
        # page at its edge (the step's picture shows them), until they lift.
        ("gesture-held", play(sidebar, f"s8,0 {gesture_moves(40, 0, 6)}"), held),
        ("gesture-let-go", play(sidebar, "e"), closed()),
        # In, then back out past where it began, in one gesture.
        ("gesture-open-and-back", play(sidebar, f"s8,0 {gesture_moves(40, 0, 6)} {gesture_moves(-40, 0, 9)} w600 e"),
         closed()),
        # A new touch while the inertia of the swipe in still runs takes the Library back.
        ("gesture-interrupted",
         play(sidebar, f"{gesture_swipe(48, inertia=False)} m38,0 m30,0 m24,0 w150 {gesture_swipe(-48)}"), closed()),
        # The Mac's order.
        ("gesture-mac-open", play(sidebar, gesture_swipe(48, "mac")), opened("Downloads")),
        # A mouse wheel over the Library scrolls its list and moves nothing else.
        ("gesture-wheel", play(library, "l0,-3 l0,-3 l0,3 l0,3 l-1,0 l1,0"), opened("Downloads")),
        ("gesture-mac-close", play(library, gesture_swipe(-48, "mac")), closed()),
        # Moves with no start and no end, as a device without phases sends them: the Library follows, and counts
        # them as let go once they stop. Past half its width, so it closes however slowly the moves came: the wait
        # that ends them makes the swipe a slow one where the events come 30 ms apart (Windows' timer).
        ("gesture-open-by-command", pressed("library downloads"), opened("Downloads")),
        ("gesture-phaseless", play(library, gesture_moves(-60, 0, 8)), closed()),
        # Between Spaces: the inertia turns no second page and scrolls no list.
        # Traced for its frames' times: no page moves here, so they tell what moving the page costs a frame above.
        ("gesture-space-next", play(sidebar, gesture_swipe(-48), "gesture-space-next"),
         lambda state: at_rest(state) + expect(state, space="Work", pager=1, library=None, list_offset=0)),
        ("gesture-space-back", play(sidebar, gesture_swipe(48)), closed()),
        ("gesture-space-stays", play(sidebar, gesture_drag(-5, 20)), closed()),
        # What reaches the window is kept as steps to play again, as a swipe on a real touchpad would be. The swipe
        # ends where it began, so it turns no page.
        ("gesture-recorded", record(sidebar, "s8,0 m-5,0 m-5,0 m2,0 e m-2,0"), recorded),
        # Past a list's end and let go, with inertia and with a cancel: the rows come back.
        ("gesture-list-pull", play(sidebar, f"s0,8 {gesture_moves(0, 40, 5)} e {gesture_inertia(0, 30)}"),
         list_at_rest),
        ("gesture-list-fling", play(sidebar, f"s0,-8 {gesture_moves(0, -40, 5)} e {gesture_inertia(0, -40)}"),
         list_at_rest),
        ("gesture-list-cancel", play(sidebar, f"s0,8 {gesture_moves(0, 40, 4)} c"), list_at_rest),
        # Spaces wider than the room the page leaves take the window, and the page leaves it whole: opened by a
        # command, on the spring alone, then by the swipe.
        ("gesture-spaces-ready", more_spaces, closed()),
        ("gesture-spaces-open", pressed("library spaces", "gesture-spaces-open"),
         opened("Spaces", "gesture-spaces-open")),
        ("gesture-spaces-left", pressed("library close", "gesture-spaces-left"),
         closed("gesture-spaces-left")),
        ("gesture-spaces-swipe-open", play(sidebar, gesture_swipe(48), "gesture-spaces-swipe-open"),
         opened("Spaces", "gesture-spaces-swipe-open")),
        ("gesture-spaces-swipe-close", play(library, gesture_swipe(-48), "gesture-spaces-swipe-close"),
         closed("gesture-spaces-swipe-close")),
        ("gesture-done", fewer_spaces, closed()),
    ]


UNSAVED_QUESTION = "Close Without Saving Your Changes?"


def unsaved_close_steps(driver: Driver) -> list[Step]:
    """A session that cannot be saved: closing the profile's last window, and Quit, ask before they lose it, save
    again on Retry and stay on Cancel (`windows/unsaved_close.rs`). The control file's `save-failure` makes the
    session's saves fail. Close Without Saving ends the app, so the scenario does not press it."""
    def refuse():
        driver.command("save-failure on")
        driver.rest(0.5)

    def allow():
        driver.command("save-failure off")
        driver.rest(0.5)

    def asked() -> bool:
        return wait(lambda: driver.state().get("dialog") == UNSAVED_QUESTION, 5)

    def close():
        driver.command("action openarc::CloseWindow")
        asked()

    def quit_app():
        driver.command("action openarc::Quit")
        # Warn Before Quitting asks first while tabs are open.
        if wait(lambda: driver.state().get("dialog") == "Quit OpenArc?", 2):
            driver.command("dialog-press Quit")
        asked()

    def answer(label: str):
        def run():
            driver.command(f"dialog-press {label}")
            # Retry saves again and, while that fails, asks again: with the question that was up before.
            time.sleep(1.5) if label == "Retry" else driver.rest(1.5)
        return run

    return [
        ("unsaved-refused", refuse, dict(session_unsaved=True, dialog=None)),
        ("unsaved-close-asks", close, dict(dialog=UNSAVED_QUESTION)),
        ("unsaved-close-cancelled", answer("Cancel"), dict(dialog=None, session_unsaved=True, sidebar=True)),
        ("unsaved-close-asks-again", close, dict(dialog=UNSAVED_QUESTION)),
        ("unsaved-retry-asks-again", answer("Retry"), dict(dialog=UNSAVED_QUESTION, session_unsaved=True)),
        ("unsaved-retry-cancelled", answer("Cancel"), dict(dialog=None)),
        ("unsaved-quit-asks", quit_app, dict(dialog=UNSAVED_QUESTION)),
        ("unsaved-quit-cancelled", answer("Cancel"), dict(dialog=None, session_unsaved=True)),
        ("unsaved-saved-again", allow, dict(session_unsaved=False, dialog=None)),
    ]


def person_steps(driver: Driver, open_location) -> list[Step]:
    """The window's basic controls played as a person plays them, with the system's pointer and keyboard: each press
    goes through the system's hit test of the window, and each leave through the page's own window. The scenario's
    other steps press through the control file, which reaches the handler whatever lies over the control."""
    site = driver.site
    seen: dict[str, object] = {}

    def anchor(identifier: str) -> tuple[float, float, float, float, float]:
        answer = driver.command(f"anchor {identifier}")
        try:
            x, y, width, height, scale = (float(part) for part in answer.split())
        except ValueError:
            raise RuntimeError(f"no place for {identifier}: {answer}") from None
        return x, y, width, height, scale

    def center(identifier: str) -> tuple[float, float, float]:
        x, y, width, height, scale = anchor(identifier)
        return x + width / 2, y + height / 2, scale

    def click(identifier: str, button: str = "left"):
        return lambda: driver.person_click(*center(identifier), button)

    def toolbar(shown: bool):
        def run():
            if bool(driver.state().get("toolbar")) != shown:
                driver.command("action openarc::ToggleSiteToolbar")
        return run

    def tab_row(title: str):
        def run():
            answer = driver.command(f"tab-anchor {title}")
            try:
                x, y, width, height, scale = (float(part) for part in answer.split())
            except ValueError:
                raise RuntimeError(f"no row {title}: {answer}") from None
            driver.person_click(x + width / 2, y + height / 2, scale)
        return run

    def drag_toolbar(dx: float, dy: float):
        def run():
            seen["origin"] = driver.window_origin()
            # An empty place of the toolbar: between Reload and the address.
            x, y, width, height, scale = anchor("browser.site.reload")
            address = anchor("browser.site-toolbar.url")[0]
            start = (x + width + (address - x - width) / 2, y + height / 2)
            seen["moved"] = (round(dx * scale), round(dy * scale))
            driver.person_drag(start, (start[0] + dx, start[1] + dy), scale)
        return run

    def tabs_on_top(shown: bool):
        def run():
            for flag in (AGENT_ACCESS, AGENT_AUTO_APPROVE):
                driver.command(f"pref-flag {flag} 1")
            answer = driver.agent_call("settings", "set", "tabs-position", "top" if shown else "sidebar")
            if answer.returncode != 0:
                raise RuntimeError((answer.stderr or answer.stdout).strip()[:200])
            driver.rest(0.5)
        return run

    def drag_tab_bar(dx: float, dy: float):
        def run():
            seen["origin"] = driver.window_origin()
            # The bar's free place, which it keeps past the button after the last tab.
            x, y, width, height, scale = anchor("browser.top-tabs.new-tab")
            start = (x + width + 16, y + height / 2)
            seen["moved"] = (round(dx * scale), round(dy * scale))
            driver.person_drag(start, (start[0] + dx, start[1] + dy), scale)
        return run

    def copied_url(state: dict) -> list[str]:
        copied = driver.command("clipboard")
        problems = [] if copied == state.get("url") else [f"copied {copied!r}, not {state.get('url')!r}"]
        # The pointer still rests on the button: it shows hovered, not held down.
        return problems + expect(state, hovered="browser.site.copy-url")

    def place(command: str) -> tuple[float, float, float, float, float]:
        # The control answers before the window draws what the step before changed.
        deadline = time.monotonic() + 6
        while time.monotonic() < deadline:
            answer = driver.command(command)
            try:
                x, y, width, height, scale = (float(part) for part in answer.split())
                return x, y, width, height, scale
            except ValueError:
                time.sleep(POLL)
        raise RuntimeError(f"{command}: {answer}")

    def middle(command: str) -> tuple[float, float, float]:
        x, y, width, height, scale = place(command)
        return x + width / 2, y + height / 2, scale

    def chat_button(shown: bool):
        def run():
            # The toolbar's Show Chat button, and with it the preview from the window's edge.
            driver.command(f"pref-flag browser.settings.chatButtonShown {int(shown)}")
            if driver.state().get("chat_shown"):
                driver.command("action openarc::ToggleChat")
            driver.person_move_page(0.6, 0.5)
            driver.rest(1)
        return run

    def rest_on_chat_edge():
        # From the page onto the window's edge on the chat's side, where the pointer rests.
        driver.person_move_page(0.6, 0.5)
        driver.person_move(*middle("anchor browser.chat-panel.reveal"))
        driver.rest(1.5)

    def press_chat_toggle():
        # Its upper part, which lies over the toolbar's own Show Chat button.
        x, y, width, height, scale = anchor("browser.chat-panel.toggle")
        driver.person_click(x + width / 2, y + height * 0.25, scale)
        driver.rest(1)

    def press_chat_body():
        # The middle of the panel, away from its buttons and its edge.
        x, y, width, height, scale = anchor("browser.chat-panel.resize")
        toggle = anchor("browser.chat-panel.toggle")
        driver.person_click((x + toggle[0]) / 2, y + height / 2, scale)
        driver.rest(1)

    def drag_chat_edge(dx: float):
        def run():
            seen["chat_width"] = driver.state().get("chat_width")
            x, y, width, height, scale = anchor("browser.chat-panel.resize")
            start = (x + width / 2, y + height / 2)
            driver.person_drag(start, (start[0] + dx, start[1]), scale)
            driver.rest(0.5)
        return run

    def chat_wider(by: float):
        def check(state: dict) -> list[str]:
            before, now = seen.get("chat_width"), state.get("chat_width")
            problems = expect(state, chat_presentation="preview")
            if before is None or now is None or abs(now - before - by) > 3:
                problems.append(f"the chat is {now} wide after {before}, not {by:+g}")
            return problems
        return check

    def drag_sidebar_edge(dx: float):
        def run():
            # The handle fills the 8 pt gap before the page.
            page = driver.state()["page_left"]
            seen.setdefault("page_left", page)
            scale = anchor("browser.sidebar.toggle")[4]
            driver.person_drag((page - 4, 300), (page - 4 + dx, 300), scale)
            driver.rest(0.5)
        return run

    def sidebar_wider(by: float):
        """Than before the first of its drags."""
        def check(state: dict) -> list[str]:
            moved = state["page_left"] - seen["page_left"]
            return [] if abs(moved - by) <= 1 else [f"the sidebar's edge is {moved:+g} from its place, not {by:+g}"]
        return check

    def new_tab(page: str):
        def run():
            seen["tabs"] = len(driver.state().get("tabs") or [])
            answer = driver.command(f"set-check-clipboard {site}/{page}")
            if answer != "ok":
                raise RuntimeError(answer)
            driver.command("action openarc::PasteUrlAsNewTab")
        return run

    def onto_close(title: str):
        def run():
            # The row first, as a hand comes to its button: the button is there only under the pointer.
            driver.person_move(*middle(f"tab-anchor {title}"))
            driver.person_move(*middle(f"tab-close-anchor {title}"))
        return run

    def tab_closed(state: dict) -> list[str]:
        tabs = len(state.get("tabs") or [])
        problems = [] if tabs == seen.get("tabs") else [f"{tabs} tabs, not the {seen.get('tabs')} before it opened"]
        return problems + expect(state, shown=lambda title: not str(title).startswith("Loads"))

    def settings_closed(state: dict) -> list[str]:
        return ["Settings still shows"] if driver.window_titled("General") else []

    def window_moved(state: dict) -> list[str]:
        before, moved = seen.get("origin"), seen.get("moved")
        now = driver.window_origin()
        if before is None or moved is None:
            return ["the drag did not start"]
        wanted = (before[0] + moved[0], before[1] + moved[1])
        near = abs(now[0] - wanted[0]) <= 3 and abs(now[1] - wanted[1]) <= 3
        if near:
            return []
        # What the press may have reached in place of the window's drag area.
        reached = {key: state.get(key) for key in ("command_bar", "hovered", "menu", "site_controls")}
        return [f"the window is at {now}, {wanted} wanted (from {before}); {reached}"]

    def popup_frame(name: str) -> list:
        # Acrylic would fill the system's frame around the open pop-up as a light band.
        return [(name, lambda: None, lambda state: driver.popup_problems())] if driver.frames_popups() else []

    return [
        ("person-page", open_location(f"{site}/blue.html"), dict(shown="Blue")),
        # The app's button in the window's own title strip: its menu has what the Mac has in its menu bar.
        *([("person-window-menu", click("browser.window.menu"),
            dict(menu=lambda items: {"Settings…", "File", "Help"} <= set(items or []))),
           *popup_frame("person-window-menu-frame"),
           ("person-window-menu-closed", lambda: driver.key("Escape"), dict(menu=None))]
          if driver.draws_title_strip() else []),
        # The + over the dock: its menu's window is clear around the black card, so it has no frame of the system's.
        *([("person-create-menu", click("browser.sidebar.create-space"), lambda state: driver.popup_problems()),
           ("person-create-menu-closed", lambda: driver.key("Escape"), dict(sidebar=True))]
          if driver.frames_popups() else []),
        ("person-toolbar-shown", toolbar(True), dict(toolbar=True, sidebar=True)),
        # The sidebar's button, which lies over the header's window drag area.
        ("person-sidebar-button-hides", click("browser.sidebar.toggle"), dict(sidebar=False)),
        # Ctrl+S from the page shows it again: the page never takes the key.
        ("person-sidebar-key-shows", lambda: driver.page_shortcut(0.6, 0.5, "ctrl+s"), dict(sidebar=True)),
        ("person-front-released", driver.release_front, dict(sidebar=True)),
        # The toolbar's controls lie over its window drag area.
        ("person-toolbar-address-opens", click("browser.site-toolbar.url"), dict(command_bar=True)),
        ("person-toolbar-address-closed", lambda: driver.key("Escape"), dict(command_bar=False)),
        ("person-site-controls-open", click("browser.site.controls"), dict(site_controls=True)),
        *popup_frame("person-site-controls-frame"),
        # Its own button closes the popover, as any press outside it does.
        ("person-site-controls-button-closes", click("browser.site.controls"), dict(site_controls=False)),
        # Hover follows the pointer onto a button and lets go when the pointer leaves for the page's own window.
        ("person-hover", lambda: driver.person_move(*center("browser.site.split-view")),
         dict(hovered=lambda identifier: bool(identifier))),
        ("person-hover-leaves-to-page", lambda: driver.person_move_page(0.6, 0.5), dict(hovered=None)),
        # Copy URL copies the page's address and comes back up (the check's own clipboard takes it).
        ("person-copy-url", click("browser.site.copy-url"), copied_url),
        # Back and Forward walk the tab's history.
        ("person-history-page", open_location(f"{site}/green.html"), dict(shown="Green")),
        ("person-back-button", click("browser.site.back"), dict(shown="Blue")),
        ("person-forward-button", click("browser.site.forward"), dict(shown="Green")),
        # The Split View button offers its sides.
        ("person-split-menu", click("browser.site.split-view"), dict(menu=lambda items: bool(items))),
        ("person-split-menu-closed", lambda: driver.key("Escape"), dict(menu=None)),
        # An empty place of the toolbar moves the window, and back.
        *([("person-toolbar-drags-window", drag_toolbar(40, 30), window_moved),
           ("person-toolbar-drags-back", drag_toolbar(-40, -30), window_moved)] if driver.moves_windows() else []),
        # A row of the sidebar shows its tab.
        ("person-tab-row", tab_row("Red"), dict(shown="Red")),
        # New Tab opens the command bar; a press on its first row opens what was typed.
        ("person-new-tab-button", click("browser.sidebar.new-tab"), dict(command_bar=True)),
        ("person-command-bar-typed", lambda: driver.type_text(f"{site.split('://')[-1]}/green.html"),
         dict(command_bar=True)),
        ("person-command-bar-row", lambda: driver.person_click(*middle("command-bar-row 0")),
         dict(command_bar=False, shown="Green")),
        # Reload loads the page again.
        ("person-loads-tab", new_tab("loads.html"), dict(shown="Loads: 1")),
        ("person-reload-button", click("browser.site.reload"), dict(shown="Loads: 2")),
        # The row's close button comes under the pointer and closes the tab.
        ("person-tab-close-hover", onto_close("Loads"),
         dict(hovered=lambda identifier: str(identifier).startswith("browser.sidebar.close-tab."))),
        ("person-tab-close-button", lambda: driver.person_click(*middle("tab-close-anchor Loads")), tab_closed),
        # Settings closes by its title bar's button.
        *([("person-settings-open", lambda: (driver.command("settings general"), driver.rest(2)),
            lambda state: [] if driver.window_titled("General") else ["Settings did not open"]),
           ("person-settings-close-button", lambda: driver.person_close_window("General"), settings_closed)]
          if driver.closes_windows() else []),
        # The bar of tabs along the top fills the title strip: the app's button lies over it, and its empty place
        # moves the window.
        ("person-top-tabs-shown", tabs_on_top(True), dict(top_tabs=True)),
        *([("person-top-tabs-window-menu", click("browser.window.menu"), dict(menu=lambda items: bool(items))),
           ("person-top-tabs-window-menu-closed", lambda: driver.key("Escape"), dict(menu=None))]
          if driver.draws_title_strip() else []),
        *([("person-top-tabs-drag-window", drag_tab_bar(40, 30), window_moved),
           ("person-top-tabs-drag-back", drag_tab_bar(-40, -30), window_moved)] if driver.moves_windows() else []),
        ("person-top-tabs-hidden", tabs_on_top(False), dict(top_tabs=False)),
        ("person-toolbar-hidden", toolbar(False), dict(toolbar=False)),
        # The address row's menu, with the toolbar's commands.
        ("person-address-menu", click("browser.sidebar.url", "right"),
         dict(menu=lambda items: bool(items) and len(items) >= 3)),
        ("person-address-menu-closed", lambda: driver.key("Escape"), dict(menu=None)),
        # The sidebar's edge follows the pointer, stops at 152 and 500 pt, and let go near the usual width, takes it.
        ("person-sidebar-edge-widens", drag_sidebar_edge(100), sidebar_wider(100)),
        ("person-sidebar-edge-narrows", drag_sidebar_edge(-60), sidebar_wider(40)),
        ("person-sidebar-edge-least", drag_sidebar_edge(-140), sidebar_wider(-76)),
        ("person-sidebar-edge-most", drag_sidebar_edge(400), sidebar_wider(272)),
        ("person-sidebar-edge-usual", drag_sidebar_edge(-262), sidebar_wider(0)),
        # The chat's preview: the pointer resting on the window's edge shows it.
        ("person-chat-preview-ready", chat_button(True), dict(chat_presentation="hidden")),
        ("person-chat-preview-reveals", rest_on_chat_edge, dict(chat_presentation="preview")),
        # Its Show Chat button lies over the toolbar's: the pointer there is on the panel's alone, and a press
        # anywhere on it keeps the chat beside the page, where the same press hides it.
        ("person-chat-preview-toggle-hover",
         lambda: (driver.person_move(*center("browser.chat-panel.toggle")), driver.rest(1)),
         dict(chat_presentation="preview", hovered=None)),
        ("person-chat-preview-toggle-pins", press_chat_toggle, dict(chat_presentation="pinned")),
        # The pointer rests on the button, whose tooltip shows; hidden by its shortcut's command, the panel takes
        # the tooltip with it, though the pointer never moved (the button's hover ends with its last frame).
        ("person-chat-toggle-tooltip", lambda: None, dict(chat_presentation="pinned", tooltips=1)),
        ("person-chat-command-hides-tooltip",
         lambda: (driver.command("action openarc::ToggleChat"), driver.rest(1.5)),
         dict(chat_presentation="hidden", tooltips=0)),
        ("person-chat-command-shows", lambda: (driver.command("action openarc::ToggleChat"), driver.rest(1.5)),
         dict(chat_presentation="pinned")),
        ("person-chat-toggle-hides", press_chat_toggle, dict(chat_presentation="hidden")),
        # Its inner edge widens and narrows the preview, which stays.
        ("person-chat-preview-again", rest_on_chat_edge, dict(chat_presentation="preview")),
        # A press inside it is the panel's own, and leaves it a preview: only Show Chat keeps it beside the page.
        ("person-chat-preview-press-stays", press_chat_body, dict(chat_presentation="preview")),
        ("person-chat-preview-edge-widens", drag_chat_edge(-80), chat_wider(80)),
        ("person-chat-preview-edge-narrows", drag_chat_edge(80), chat_wider(-80)),
        # It goes once the pointer has left it for the page, whose own window takes the pointer.
        ("person-chat-preview-leaves", lambda: (driver.person_move_page(0.3, 0.5), driver.rest(1.5)),
         dict(chat_presentation="hidden")),
        ("person-chat-preview-done", chat_button(False), dict(chat_presentation="hidden")),
    ]


# The corners of a panel floating over the page (the floating sidebar's and the chat preview's), in points.
FLOATING_PANEL_RADIUS = 12.
# How far two pixels of one background may differ, a channel: a blurred background is not one flat color.
SAME_BACKGROUND = 10


def floating_panel_problems(picture, origin: tuple[int, int], scale: float, part: tuple[float, ...]) -> list[str]:
    """What is wrong with a floating panel in a picture of the window (`picture`, RGB, the window's content from
    `origin`): `part` is its `x y width height radius` in points, `scale` pixels a point.

    The panel lies 5 pt from the window's edges, in the window's margin. Outside its rounded border each corner must
    show what the window shows beside it there, not a square fill of the panel's; and the strip inside its edge,
    where it has no content, must show the window's background, as the docked sidebar does."""
    x, y, width, height, radius = part
    left, top = origin[0] + round(x * scale), origin[1] + round(y * scale)
    right, bottom = origin[0] + round((x + width) * scale), origin[1] + round((y + height) * scale)
    corner = radius * scale
    # In the corner's square and outside its arc; beside the panel, in the margin; inside the panel past its border.
    inset, beside, edge = max(1, round(corner / 8)), max(2, round(corner / 6)), max(3, round(corner / 4))
    if corner < 8 or left - beside < 0 or right + beside > picture.width:
        return [f"no room to look at the corners of {part} at {scale}"]

    def same(first: tuple[int, int], second: tuple[int, int]) -> bool:
        return all(abs(a - b) <= SAME_BACKGROUND for a, b in zip(picture.getpixel(first), picture.getpixel(second)))

    problems = []
    rows = {"top": top + inset, "bottom": bottom - 1 - inset}
    columns = {"left": (left + inset, left - beside), "right": (right - 1 - inset, right - 1 + beside)}
    for row_name, row in rows.items():
        for column_name, (inside, outside) in columns.items():
            if not same((inside, row), (outside, row)):
                problems.append(f"the panel at {x:g},{y:g} shows {picture.getpixel((inside, row))} outside its "
                                f"{row_name} {column_name} corner, where the window shows "
                                f"{picture.getpixel((outside, row))}")
    # Level with the panel's middle: the margin between the panel and the window's edge it floats from, and the
    # panel just inside that edge. A Space's theme changes little over so few pixels.
    middle = (top + bottom) // 2
    margin, place = ((left - beside, middle), (left + edge, middle)) if x < 2 * radius else (
        (right - 1 + beside, middle), (right - 1 - edge, middle))
    if not same(place, margin):
        problems.append(f"the panel at {x:g},{y:g} is {picture.getpixel(place)} inside its edge, not the window's "
                        f"{picture.getpixel(margin)}")
    return problems


def floating_panel_steps(driver: Driver, open_location) -> list[Step]:
    """The sidebar floating over the page and the chat's preview from the window's other edge, in a picture of the
    screen: each is cut to its rounded corners and lies on the window's own background, as the docked sidebar does,
    over a dark page, a light one and a Space's theme. No pointer takes part: Reveal Current Tab floats the hidden sidebar out, and
    the control file's `chat-preview` the chat."""
    site = driver.site

    def panels() -> tuple[float, list[tuple[float, ...]]]:
        scale, *parts = driver.command("over-pages").split("; ")
        rows = [tuple(float(value) for value in part.split()) for part in parts]
        return float(scale), [row for row in rows if len(row) == 5 and row[4] == FLOATING_PANEL_RADIUS]

    def page(name: str, title: str):
        def run():
            # Typed into the command bar: once more if the keys went by it as the panels left.
            for _ in range(2):
                open_location(f"{site}/{name}")()
                if wait(lambda: driver.state().get("shown") == title, 8):
                    return
        return run

    def float_out():
        if driver.state().get("sidebar"):
            driver.command("action openarc::ToggleSidebar")
            driver.rest(1.5)
        driver.command("action openarc::RevealCurrentTab")
        answer = driver.command("chat-preview")
        if answer != "ok":
            raise RuntimeError(answer)
        # Both come out on a spring.
        driver.rest(1.5)

    def put_back():
        driver.command("chat-preview off")
        if not driver.state().get("sidebar"):
            driver.command("action openarc::ToggleSidebar")
        driver.rest(1.5)

    def floating(name: str):
        def check(state: dict) -> list[str]:
            from PIL import Image

            scale, parts = panels()
            if len(parts) != 2:
                return [f"{len(parts)} floating panels, not the sidebar and the chat: {parts}"]
            picture = driver.screen_picture(f"{name}-screen")
            if picture is None:
                return ["no picture of the screen"]
            with Image.open(picture) as image:
                image = image.convert("RGB")
                origin = driver.picture_origin()
                return [problem for part in parts for problem in floating_panel_problems(image, origin, scale, part)]
        return check

    return [
        ("floating-dark-page", page("black.html", "Black"), dict(shown="Black", sidebar=True)),
        ("floating-panels-dark", float_out, floating("floating-panels-dark")),
        ("floating-dark-put-back", put_back, dict(sidebar=True, chat_shown=False)),
        ("floating-light-page", page("white.html", "White"), dict(shown="White", sidebar=True)),
        ("floating-panels-light", float_out, floating("floating-panels-light")),
        ("floating-light-put-back", put_back, dict(sidebar=True, chat_shown=False)),
        # In a Space with a theme both show the part of it that lies at their place, and nothing of it outside
        # their corners.
        ("floating-theme-space", lambda: driver.command("action openarc::NextSpace"), dict(space="Work")),
        ("floating-panels-theme", float_out, floating("floating-panels-theme")),
        ("floating-theme-put-back", lambda: (put_back(), driver.command("action openarc::PreviousSpace")),
         dict(sidebar=True, chat_shown=False, space=lambda title: title != "Work")),
    ]


def split_ring_problems(picture, origin: tuple[int, int], scale: float, part: tuple[float, ...],
                        color: tuple[int, int, int] = (0, 0, 0)) -> list[str]:
    """Where the focused Split View pane's ring is missing in a picture of the window (`picture`, RGB, the window's
    content from `origin`): `part` is its `x y width height radius border` in points, `scale` pixels a point. The ring
    must show at the middle of each side, and the pane's page, not the ring, a few points inside the lower three."""
    x, y, width, height, _, border = part
    left, top = origin[0] + round(x * scale), origin[1] + round(y * scale)
    right, bottom = origin[0] + round((x + width) * scale) - 1, origin[1] + round((y + height) * scale) - 1
    across, down = (left + right) // 2, (top + bottom) // 2
    # The middle of the ring's own width, and a place past it.
    ring, inside = int(border * scale / 2), round(border * scale) + 3
    sides = {
        "top": ((across, top + ring), None),
        "left": ((left + ring, down), (left + inside, down)),
        "right": ((right - ring, down), (right - inside, down)),
        "bottom": ((across, bottom - ring), (across, bottom - inside)),
    }

    def shows_ring(place: tuple[int, int]) -> bool:
        return all(abs(a - b) <= SAME_BACKGROUND for a, b in zip(picture.getpixel(place), color))

    problems = []
    for name, (on, within) in sides.items():
        if not shows_ring(on):
            problems.append(f"no ring on the pane's {name} side: {picture.getpixel(on)}")
        if within and shows_ring(within):
            problems.append(f"the ring covers the page inside the pane's {name} side")
    return problems


def split_ring_steps(driver: Driver) -> list[Step]:
    """The focused pane's ring in Split View goes round the whole pane, over its page too, which is a window of its own
    on Windows and X11 and covers what the shell draws."""
    def split():
        if driver.command("press-tab Green") != "ok" or not wait(lambda: driver.state().get("shown") == "Green", 8):
            raise RuntimeError("could not select Green")
        answer = driver.command("open-in-split Blue")
        if answer != "ok":
            raise RuntimeError(answer)
        driver.rest(1.5)

    def ring(state: dict) -> list[str]:
        from PIL import Image

        scale, *parts = driver.command("over-pages").split("; ")
        rows = [row for row in (tuple(float(value) for value in part.split()) for part in parts) if len(row) == 6]
        if len(rows) != 1:
            return [f"{len(rows)} rings over the pages, not one: {rows}"]
        picture = driver.screen_picture("split-ring-screen")
        if picture is None:
            return ["no picture of the screen"]
        with Image.open(picture) as image:
            return split_ring_problems(image.convert("RGB"), driver.picture_origin(), float(scale), rows[0])

    return [
        ("split-ring", split, ring),
        ("split-ring-separated", lambda: driver.command("action openarc::SeparateSplit"),
         lambda state: [] if all(len(part.split()) != 6 for part in driver.command("over-pages").split("; ")[1:])
         else ["the ring stayed after the split"]),
    ]


def small_gaps_steps(driver: Driver, open_location) -> list[Step]:
    """Exercise the action notes and check that each modified click and paste opens one tab."""
    press = lambda line: lambda: driver.command(line)  # noqa: E731
    site = driver.site
    before = 0

    def opening(command: str):
        def run():
            nonlocal before
            tabs = driver.state().get("tabs")
            if tabs is None:
                raise RuntimeError("cannot count tabs before opening")
            before = len(tabs)
            if command == "action openarc::PasteUrlAsNewTab":
                answer = driver.command(f"set-check-clipboard {site}/teal.html")
                if answer != "ok":
                    raise RuntimeError(answer)
            driver.command(command)
        return run

    def one_more_tab(**wanted):
        def check(state: dict) -> list[str]:
            return expect(state, tabs=lambda tabs: len(tabs or []) == before + 1, **wanted)
        return check

    return [
        ("paste-url-new-tab", opening("action openarc::PasteUrlAsNewTab"),
         one_more_tab(shown="Teal", url=lambda url: (url or "").endswith("/teal.html"))),
        ("note-archived", press("action openarc::CloseTab"),
         dict(page_note=None, tabs=lambda tabs: len(tabs or []) == before)),
        ("note-archived-undo", press("action openarc::RestoreLastClosedTab"),
         one_more_tab(shown="Teal", page_note=None)),
        ("nav-click-page", open_location(f"{site}/keys.html"), dict(shown="Keys")),
        ("nav-click-back", opening("nav-click back"),
         one_more_tab(shown="Keys", sidebar=True, page_note=None)),
        ("nav-click-hide-sidebar", press("action openarc::ToggleSidebar"), dict(sidebar=False)),
        ("nav-click-back-hidden", opening("nav-click back"),
         one_more_tab(shown="Keys", sidebar=False, page_note="New Tab Created")),
        ("nav-click-restore-sidebar", press("action openarc::ToggleSidebar"), dict(sidebar=True)),
        ("nav-click-show", press("press-tab Teal"), dict(shown="Teal")),
        ("nav-click-reload", opening("nav-click reload"), one_more_tab(shown="Teal")),
    ]


# The chat's stand-in for OpenAI (chat_stub.py), on the build host's loopback, which Windows shares.
CHAT_STUB_PORT = 47758
# The pages' server under a name Chrome does not take for this computer: a file from it comes over plain http.
PLAIN_HOST = "plain.example"
PLAIN_HOST_RULE = f"MAP {PLAIN_HOST} 127.0.0.1"
# The HTTP sign-in endpoint (parity/pages/auth_server.py) and its test account, for the run's loopback only.
AUTH_PORT = 47732
AUTH_USER = "parity-user"
AUTH_PASSWORD = "parity-pass"
CHAT_TOKEN_URL = f"http://127.0.0.1:{CHAT_STUB_PORT}/api/accounts/oauth/token"
# The agent's provider for the run: the stand-in's Chat Completions, picked for every chat.
CHAT_MODELS = {"providers": {"stub": {
    "baseUrl": f"http://127.0.0.1:{CHAT_STUB_PORT}/v1",
    "api": "openai-completions",
    "apiKey": "stub",
    "models": [{"id": "stub-model", "name": "Stub Model"}],
}}}
CHAT_SETTINGS = {"defaultProvider": "stub", "defaultModel": "stub-model", "defaultThinkingLevel": "off"}
# Max's tasks go to the stand-in's Responses API (`OPENARC_MAX_OPENAI_URL`) with the chat's sign-in.
MAX_OPENAI_URL = f"http://127.0.0.1:{CHAT_STUB_PORT}/v1"
# The fixture's pages Tidy Tabs sorts: three of cooking, three of travel.
MAX_PAGES = ["pasta", "ramen", "sourdough", "lisbon", "kyoto", "reykjavik"]


def password_settings_steps(driver: Driver) -> list[Step]:
    """Settings ▸ Passwords over the two sign-ins the steps before kept in the run's own credential store: both listed,
    Copy puts the first one's password on the clipboard (the run's own on Linux and Windows,
    `OPENARC_PARITY_CLIPBOARD`), Edit renames the other one and changes its
    password (typed into the editor), whose password Copy then gives, and the editor's Delete takes it away. The first
    stays for the Ladybird steps' fill. The run takes the system's question before a password shows as answered
    (`OPENARC_PARITY_AUTHENTICATION`); Linux asks none."""
    host = driver.site.split(":")[0]
    renamed, edited = "parity-renamed", "edited-secret"

    def rows() -> list[str]:
        answer = driver.command("passwords")
        return [] if answer.startswith("error") or answer == "none" else answer.split("; ")

    def listed(name: str, *usernames: str):
        def check(state: dict) -> list[str]:
            wanted = [f"{host} {username}" for username in usernames]
            have = rows()
            driver.window_shot("Passwords", name)
            return [] if have == wanted else [f"Passwords lists {have!r}, not {wanted!r}"]
        return check

    def copied(password: str):
        def check(state: dict) -> list[str]:
            have = driver.command("clipboard")
            return [] if have == password else [f"the clipboard holds {have!r}, not {password!r}"]
        return check

    def editor_shown(name: str):
        title = f"Edit Password for {host}"

        def check(state: dict) -> list[str]:
            problems = expect(state, dialog=title)
            if not problems:
                driver.window_shot(title, name)
            return problems
        return check

    def edit():
        # The password field has the keys first; Tab goes to the username's.
        driver.key("ctrl+a")
        driver.type_text(edited)
        driver.key("Tab")
        driver.key("ctrl+a")
        driver.type_text(renamed)
        driver.command("dialog-press Save")

    return [
        ("settings-passwords-listed", lambda: (driver.command("settings passwords"), driver.rest(2)),
         listed("settings-passwords-listed", OTHER_USERNAME, USERNAME)),
        ("settings-password-copied", lambda: driver.command("password-row copy 1"), copied(f"{USERNAME}-secret")),
        ("settings-password-edit-asked", lambda: driver.command("password-row edit 0"),
         editor_shown("settings-password-editor")),
        ("settings-password-edited", edit, listed("settings-password-edited", renamed, USERNAME)),
        ("settings-password-edited-copied", lambda: driver.command("password-row copy 0"), copied(edited)),
        ("settings-password-delete-asked", lambda: driver.command("password-row edit 0"),
         editor_shown("settings-password-delete-editor")),
        ("settings-password-deleted", lambda: driver.command("dialog-press Delete"),
         listed("settings-password-deleted", USERNAME)),
        ("settings-passwords-closed", lambda: (driver.command("settings-close"), driver.rest(1)), dict(dialog=None)),
    ]


def chat_steps(driver: Driver) -> list[Step]:
    """The chat (docs/chat.md): the panel, the assistant installed from its release, Sign in with ChatGPT up to
    OpenAI's page and back through the loopback callback (the stand-in answers the token request), then a message
    the stand-in model answers by opening a page in the browser through the chat's socket and `openarc mcp`."""
    site = driver.site
    press = lambda line: lambda: driver.command(line)  # noqa: E731

    def chat(state: dict) -> dict:
        return state.get("chat") or {}

    def install():
        state = chat(driver.state())
        if state.get("install") != "installed":
            driver.command("chat installAgent")
            wait(lambda: not str(chat(driver.state()).get("install", "")).startswith(("downloading", "installing")),
                 400)

    def sign_in():
        driver.command("chat signIn")
        wait(lambda: chat(driver.state()).get("sign_in_url"), 20)

    def callback():
        url = chat(driver.state()).get("sign_in_url") or ""
        query = dict(part.split("=", 1) for part in url.split("?", 1)[-1].split("&") if "=" in part)
        target = f"/auth/callback?code=parity-code&state={query.get('state', '')}&client_id=parity-client"
        driver.chat_callback(target)

    def send():
        # The agent starts once the signed-in panel shows; the message waits for it.
        started = lambda: str(chat(driver.state()).get("state"))  # noqa: E731
        wait(lambda: started().startswith(("Ready", "Failed")), 60)
        if started().startswith("Failed"):
            raise RuntimeError(f"the agent did not start: {started()}")
        driver.take_keyboard()
        if driver.name == "windows" and driver.state().get("chat_shown"):
            # Reopen the panel after sign-in so the newly installed editor takes the keyboard
            # even when the test window is in the background.
            driver.command("action openarc::ToggleChat")
            if not wait(lambda: driver.state().get("chat_shown") is False, 5):
                raise RuntimeError("chat panel did not close after sign-in")
        driver.command("action openarc::NewChat")
        driver.rest(1.5)
        driver.type_text(f"Please open http://{site}/blue.html")
        driver.key("Return")
        wait(lambda: any(item.startswith("assistant: Done") for item in chat(driver.state()).get("items") or []), 90)

    def say(text: str):
        driver.take_keyboard()
        driver.command("action openarc::ToggleChat")
        driver.rest(1)
        driver.command("action openarc::ToggleChat")
        driver.rest(1.5)
        driver.type_text(text)
        driver.key("Return")
        wait(lambda: not chat(driver.state()).get("running") and any(
            item.startswith("tool Done: Show") for item in chat(driver.state()).get("items") or []), 60)
        driver.rest(3)

    def shown_page(state: dict) -> list[str]:
        items = chat(state).get("items") or []
        problems = [] if any(item.startswith("tool Done: Show") for item in items) else [f"no page in {items!r}"]
        if not state.get("chat_pages"):
            problems.append("no page shows in the conversation")
        return problems

    def ask():
        # The panel shown again gives its field the keyboard, wherever the answer's page left it.
        driver.take_keyboard()
        driver.command("action openarc::ToggleChat")
        driver.rest(1)
        driver.command("action openarc::ToggleChat")
        driver.rest(1.5)
        driver.type_text("Please run echo parity")
        driver.key("Return")
        wait(lambda: any(item.startswith("question:") for item in chat(driver.state()).get("items") or []), 60)

    def asked(state: dict) -> list[str]:
        items = chat(state).get("items") or []
        if not any(item.startswith("question: Run a command on this") for item in items):
            return [f"no question in {items!r}"]
        return []

    def answered(state: dict) -> list[str]:
        items = chat(state).get("items") or []
        problems = []
        if not any(item.startswith("user: Please open") for item in items):
            problems.append(f"no message in {items!r} (the field holds {state.get('chat_field')!r})")
        # The step's verb follows the interface's language, which is the system's (Russian on the Windows laptop).
        if not any(item.startswith("tool Done: ") and "blue.html" in item for item in items):
            problems.append(f"no page opened in {items!r}")
        if not state.get("agents_heading"):
            problems.append("no Agents heading for the tab the chat opened")
        if not any(item.startswith("assistant: Done. The browser said") for item in items):
            problems.append(f"no answer in {items!r}")
        return problems

    return [
        ("chat-show", press("action openarc::ToggleChat"),
         dict(chat_shown=True, chat=lambda value: (value or {}).get("account") == "signed-out")),
        ("chat-install", install, dict(chat=lambda value: (value or {}).get("install") == "installed")),
        # OpenAI's page, in a tab of its own: it moves on to its sign-in form.
        ("chat-sign-in", sign_in,
         dict(chat=lambda value: (value or {}).get("account") == "signing-in",
              url=lambda url: (url or "").startswith("https://auth.openai.com/"))),
        ("chat-signed-in", callback,
         dict(chat=lambda value: (value or {}).get("account") == "signed-in parity@example.com",
              url=lambda url: not (url or "").startswith("https://auth.openai.com/"))),
        ("chat-answer", send, answered),
        # The field keeps the keyboard while the page the agent opened is made in a background tab: what is typed next
        # goes into it.
        ("chat-field-kept", lambda: driver.type_text("kept"), dict(chat_field="kept")),
        ("chat-field-cleared", lambda: (driver.key("ctrl+a"), driver.key("BackSpace")),
         dict(chat_field=lambda text: not text)),
        # A page the assistant shows sits in the conversation.
        ("chat-html", lambda: say("Please show the bars"), shown_page),
        # A command asks the person first: a card with the extension's three answers.
        ("chat-question", ask, asked),
        ("chat-hide", press("action openarc::ToggleChat"), dict(chat_shown=False)),
    ]


def max_steps(driver: Driver) -> list[Step]:
    """Max on the ChatGPT plan (docs/max.md), after the chat's sign-in: Tidy Tabs sorts six Today tabs under the
    stand-in's headings, on the lightest model of the plan's list at low reasoning (the stand-in refuses any other),
    and Summarize streams the stand-in's summary into Reader without its lead-in."""
    site = driver.site

    def max_state(state: dict) -> dict:
        return state.get("max") or {}

    def tidy():
        driver.command("max-features tidyTabs")
        for page in MAX_PAGES:
            driver.take_keyboard()
            driver.command("action openarc::NewTab")
            driver.rest(1.0)
            driver.type_text(f"http://{site}/max/{page}.html")
            driver.key("Return")
            wait(lambda: f"/max/{page}.html" in (driver.state().get("url") or ""), 5)
            driver.rest(1.5)
        driver.rest(2)
        driver.command("action openarc::TidyTodayTabs")
        wait(lambda: len(max_state(driver.state()).get("groups") or []) >= 2, 30)

    def tidied(state: dict) -> list[str]:
        problems = []
        groups = max_state(state).get("groups") or []
        if not {"Cooking", "Travel"} <= set(groups):
            problems.append(f"the headings are {groups!r}")
        if max_state(state).get("model") != "gpt-6-luna":
            problems.append(f"the model is {max_state(state).get('model')!r}")
        return problems

    def summarize():
        # The rows may still move under their new headings, and a click then lands on another one.
        for _ in range(3):
            driver.command("press-tab A Week in Kyoto")
            if wait(lambda: (driver.state().get("shown") or "").startswith("A Week in Kyoto"), 2):
                break
        driver.rest(2)
        driver.command("action openarc::SummarizePage")
        wait(lambda: str(max_state(driver.state()).get("summary") or "").startswith("Parity summary"), 30)

    return [
        ("max-signed-in", lambda: None,
         dict(max=lambda value: (value or {}).get("provider") == "chatgpt" and (value or {}).get("available") is True)),
        ("max-tidy-tabs", tidy, tidied),
        ("max-summary", summarize,
         dict(max=lambda value: str((value or {}).get("summary") or "").startswith("Parity summary: "),
              shown=lambda title: (title or "").startswith("A Week in Kyoto"))),
        # Settings ▸ Max signed in: it names the account the features run on.
        ("max-settings-signed-in", lambda: (driver.command("settings max"), driver.rest(2)),
         dict(max=lambda value: (value or {}).get("available") is True)),
        ("max-done", lambda: (driver.command("settings-close"), driver.command("action openarc::ToggleReader"),
                              driver.command("max-features ")),
         dict(max=lambda value: (value or {}).get("available") is True)),
    ]


def sheet_steps(driver: Driver, open_location: Callable[[str], Callable[[], None]]) -> list[Step]:
    """Notify Me's and New Boost from Description's sheets, the shell's own on Windows and Linux, after Max's sign-in:
    a watch saved, changed and stopped from the sheet, its check telling the stand-in's verdict in the system's
    notification, whose click opens the page; a Boost written from a kind's example opens in its editor."""
    # At 127.0.0.1: the watch's check fetches the page itself, without Chrome, which reaches *.localhost names.
    page = f"http://{driver.local_site}/article.html"
    title = "A Long Article Title That Does Not Fit in the Sidebar Row"

    def sheet(name: str, wanted: str):
        def check(state: dict) -> list[str]:
            problems = expect(state, dialog=wanted)
            if not problems:
                driver.window_shot(wanted, name)
            return problems
        return check

    def watches(*wanted: str):
        def check(state: dict) -> list[str]:
            listed = driver.command("page-watches")
            problems = expect(state, dialog=None)
            if not all(part in listed for part in wanted) or (not wanted and listed.strip()):
                problems.append(f"the watches are {listed!r}")
            return problems
        return check

    def typed():
        driver.type_text("the price drops below 60")
        driver.rest(0.5)

    def told(state: dict) -> list[str]:
        if title not in (state.get("notifications") or []):
            return [f"the shell posted {state.get('notifications')!r}"]
        # The app's own notification: no site's icon, as the Mac's has none.
        return driver.system_notification(title, image=False)

    def boosted(state: dict) -> list[str]:
        listed = driver.command("boosts")
        problems = expect(state, dialog=None)
        if "Gray" not in listed or "editor: none" in listed:
            problems.append(f"the Boosts are {listed!r}")
        return problems

    return [
        ("notify-me-page", open_location(page), dict(shown=title)),
        ("notify-me-sheet", lambda: driver.command("action openarc::WatchPage"), sheet("notify-me-sheet", "Notify Me")),
        ("notify-me-typed", typed, sheet("notify-me-typed", "Notify Me")),
        ("notify-me-saved", lambda: driver.command("dialog-press Done"),
         watches(f"{page}\tthe price drops below 60\t2")),
        ("notify-me-existing", lambda: driver.command("action openarc::WatchPage"),
         sheet("notify-me-existing", "Notify Me")),
        ("notify-me-hourly", lambda: (driver.command("dialog-press Frequency"),
                                      driver.command("dialog-press Every 6 Hours"), driver.rest(0.5)),
         sheet("notify-me-six-hours", "Notify Me")),
        ("notify-me-changed", lambda: driver.command("dialog-press Done"),
         watches(f"{page}\tthe price drops below 60\t1")),
        ("notify-me-told", lambda: (driver.command("page-watch-check"),
                                    wait(lambda: title in (driver.state().get("notifications") or []), 30)), told),
        # A link from elsewhere opens in a small window unless Settings turned those off: a tab, here.
        ("notify-me-clicked", lambda: (driver.command("pref-flag browser.settings.littleArcEnabled 0"),
                                       driver.command("press-tab Red"), driver.command(f"notification-click {title}")),
         dict(shown=title, notifications=lambda shown: title not in (shown or []))),
        ("notify-me-stop-sheet", lambda: driver.command("action openarc::WatchPage"),
         sheet("notify-me-stop-sheet", "Notify Me")),
        ("notify-me-stopped", lambda: driver.command("dialog-press Stop Notifying"), watches()),
        ("describe-boost-sheet", lambda: driver.command("action openarc::DescribeBoost"),
         sheet("describe-boost-sheet", "Describe a Boost")),
        ("describe-boost-idea", lambda: driver.command("dialog-press Improve Focus"),
         sheet("describe-boost-idea", "Describe a Boost")),
        ("describe-boost-example", lambda: (driver.command("dialog-press Make the site grayscale"), driver.rest(0.5)),
         sheet("describe-boost-example", "Describe a Boost")),
        ("describe-boost-created", lambda: (driver.command("dialog-press Create"),
                                            wait(lambda: driver.state().get("dialog") is None, 30)), boosted),
    ]


# Another browser's profile as the import reads it: the profile picker's list and one bookmark.
IMPORT_LOCAL_STATE = json.dumps({"profile": {"info_cache": {"Default": {"name": "Parity Person",
                                                                        "active_time": 1765500000}}}})
IMPORT_BOOKMARKS = json.dumps({"version": 1, "roots": {
    "bookmark_bar": {"type": "folder", "name": "Bookmarks bar", "children": [
        {"type": "url", "name": "Parity Imported Page", "url": "http://openarc-parity.localhost:47731/teal.html"}]},
    "other": {"type": "folder", "name": "Other", "children": []},
    "synced": {"type": "folder", "name": "Mobile", "children": []}}})
# Arc's sidebar file, its ordered dictionaries flat arrays of keys and values: a Space with a pinned tab in a folder,
# and a Favorite.
IMPORT_ARC_SIDEBAR = json.dumps({"sidebar": {"containers": [{"global": {}}, {
    "spaces": ["S1", {"id": "S1", "title": "Parity Imported", "customInfo": {}, "containerIDs": ["pinned", "P1"]}],
    "topAppsContainerIDs": [{"default": True}, "TOP"],
    "items": [
        "P1", {"id": "P1", "childrenIds": ["F1"], "data": {"itemContainer": {}}},
        "F1", {"id": "F1", "title": "Docs", "childrenIds": ["T1"], "data": {"list": {}}},
        "T1", {"id": "T1", "title": "Teal", "childrenIds": [],
               "data": {"tab": {"savedURL": "http://openarc-parity.localhost:47731/teal.html", "savedTitle": "Teal"}}},
        "TOP", {"id": "TOP", "childrenIds": ["T2"], "data": {"itemContainer": {}}},
        "T2", {"id": "T2", "childrenIds": [],
               "data": {"tab": {"savedURL": "http://openarc-parity.localhost:47731/gray.html", "savedTitle": "Gray"}}},
    ]}]}})


def import_steps(driver: Driver) -> list[Step]:
    """Importing from another browser found where that system keeps it: Chrome's bookmarks (`~/.config/google-chrome`
    on Linux, `%LOCALAPPDATA%\\Google\\Chrome\\User Data` on Windows), and on Windows Arc's Spaces from its Store
    package's sidebar file."""
    chrome = ".config/google-chrome" if driver.name == "linux" else "AppData/Local/Google/Chrome/User Data"
    files = {f"{chrome}/Local State": IMPORT_LOCAL_STATE, f"{chrome}/Default/Bookmarks": IMPORT_BOOKMARKS}
    arc = "AppData/Local/Packages/TheBrowserCompany.Arc_parity/LocalCache/Local/Arc"
    if driver.name == "windows":
        files.update({f"{arc}/StorableSidebar.json": IMPORT_ARC_SIDEBAR, f"{arc}/User Data/Local State": IMPORT_LOCAL_STATE,
                      f"{arc}/User Data/Default/Preferences": "{}"})
    home: dict[str, str] = {}

    def start(source: str):
        def run():
            if "path" not in home:
                home["path"] = driver.import_fixture(files)
            answer = driver.command(f"import {source} {home['path']}")
            if answer != "ok":
                raise RuntimeError(f"import {source}: {answer}")
        return run

    def imported(*wanted: str):
        def check(state: dict) -> list[str]:
            result = "pending"
            deadline = time.monotonic() + 20
            while result == "pending" and time.monotonic() < deadline:
                result = driver.command("import-result")
                time.sleep(POLL)
            return [] if all(part in result for part in wanted) else [f"the import said {result!r}"]
        return check

    steps: list[Step] = [("import-chrome", start("chrome"), imported("Bookmarks × 1"))]
    if driver.name == "windows":
        steps.append(("import-arc", start("arc"), imported("Spaces × 1 · Pinned tabs × 1 · Folders × 1")))
    return steps


def sealed_import_steps(driver: Driver, open_location) -> list[Step]:
    """Another Chrome's saved passwords and cookies, sealed as this system's Chrome seals them: the shell writes a
    made-up profile into the import's fixture home with a test key (Windows: DPAPI for the signed-in user over an
    AES-256-GCM key, and one cookie behind the app-bound `v20`, which stays behind; Linux: `v10` and `v11`, the
    latter's test key held in memory) and imports it (`import-sealed`). Both passwords show in Settings
    ▸ Passwords and the cookie reaches the run's site. The run's credentials leave the store at its end."""
    home: dict[str, str] = {}
    wanted = ["Passwords × 2", "Sign-ins (cookies) × 1"]
    if driver.name == "windows":
        wanted.append("Chrome locks 1 of its passwords and sign-ins to itself")

    def start():
        home["path"] = driver.import_fixture({".openarc-check": "sealed"})
        answer = driver.command(f"import-sealed {home['path']}")
        if answer != "ok":
            raise RuntimeError(f"import-sealed: {answer}")

    def imported(state: dict) -> list[str]:
        result = "pending"
        deadline = time.monotonic() + 30
        while result == "pending" and time.monotonic() < deadline:
            result = driver.command("import-result")
            time.sleep(POLL)
        return [] if all(part in result for part in wanted) else [f"the import said {result!r}"]

    def listed(state: dict) -> list[str]:
        answer = driver.command("passwords")
        rows = [] if answer.startswith("error") or answer == "none" else answer.split("; ")
        driver.window_shot("Passwords", "import-sealed-passwords")
        wanted_rows = ["openarc-import.localhost imported-other", "openarc-import.localhost imported-person"]
        return [] if all(row in rows for row in wanted_rows) else [f"Passwords lists {rows!r}"]

    def copied(state: dict) -> list[str]:
        rows = driver.command("passwords").split("; ")
        row = "openarc-import.localhost imported-person"
        if row not in rows:
            return [f"no imported row among {rows!r}"]
        driver.command(f"password-row copy {rows.index(row)}")
        driver.rest(1)
        have = driver.command("clipboard")
        return [] if have == "imported-secret-1" else [f"the clipboard holds {have!r}"]

    return [
        ("import-sealed", start, imported),
        ("import-sealed-passwords", lambda: (driver.command("settings passwords"), driver.rest(2)), listed),
        ("import-sealed-password-copied", lambda: None, copied),
        ("import-sealed-passwords-closed", lambda: (driver.command("settings-close"), driver.rest(1)), dict(dialog=None)),
        ("import-sealed-cookie", open_location(f"{driver.site}/engine-cookie.html"), dict(shown="Cookie s3ss10n")),
    ]


def easel_steps(driver: Driver) -> list[Step]:
    """An Easel drawn into a picture off screen (Save as Image…, Copy as Image): the window's renderer draws the scene
    into a texture of its own, which the control file's `easel-picture` writes as a PNG."""
    shell_path, host_path = driver.data_file("easel-picture.png")
    written: dict[str, str] = {}

    def picture():
        written["answer"] = driver.command(f"easel-picture {shell_path}", timeout=30)

    def a_png(state: dict) -> list[str]:
        if written.get("answer") != "ok":
            return [f"easel-picture answered {written.get('answer')!r}"]
        head = driver.host_file_head(host_path).split()
        if len(head) != 2 or int(head[0]) < 2000 or not head[1].startswith("89504e47"):
            return [f"the picture is {head!r}"]
        return []

    def new_easel():
        written["before"] = driver.state().get("shown") or ""
        driver.command("action openarc::NewEasel")

    return [
        ("easel-new", new_easel, dict(url=lambda url: (url or "").startswith("openarc://easel/"))),
        ("easel-picture", picture, a_png),
        # Back on the page shown before: the steps after open their addresses in the shown tab, and the Easel's tab
        # keeps its Easel's title on any page it is taken to.
        ("easel-left", lambda: driver.command(f"press-tab {written.get('before')}"),
         lambda state: [] if state.get("shown") == written.get("before") and not (state.get("url") or "").startswith(
             "openarc://easel/") else [f"shown is {state.get('shown')!r} at {state.get('url')!r}"]),
    ]


def profile_extension_steps(driver: Driver, create_profile: Callable[[], object]) -> list[Step]:
    """An extension loaded at launch belongs to the initial profile. Query another before any of its pages open."""
    def primary():
        if not any(line.partition(" ")[2].startswith(EXTENSION_NAME + " ")
                   for line in driver.command("extensions").splitlines()):
            raise RuntimeError("the primary profile has no smoke extension")

    def secondary():
        reply = driver.command("profile-smoke-extension")
        if reply != "absent":
            raise RuntimeError(f"expected a separate empty registry for Profile 1, got {reply!r}")

    return [
        ("extension-primary", primary, {}),
        ("extension-closed-profile", lambda: (create_profile(), secondary()), {}),
        ("extension-primary-again", primary, {}),
    ]


def profile_steps(driver: Driver, open_location) -> list[Step]:
    """The Chrome engine's profiles: an incognito window's pages keep nothing and see nothing the profile kept, and a
    Space moved to a profile of its own keeps its sites' data apart (parity/pages/engine-storage.html names what the
    site kept before it keeps a value)."""
    site = driver.site
    storage = f"{site}/engine-storage.html"

    # A background Windows run can return focus to the regular window as Chromium
    # loads the private page. Track the window we opened, in the shell's opening order.
    private_index = None

    def windows():
        return [line.split(" ", 7) for line in driver.command("windows").split("; ")]

    def incognito_window():
        nonlocal private_index
        private_index = None
        driver.command("action openarc::NewIncognitoWindow")
        if not wait(lambda: driver.state().get("incognito") is True, 15):
            raise RuntimeError("private window did not open")
        if driver.name == "windows":
            entries = windows()
            if len(entries) != 2 or entries[-1][1:2] != ["front"]:
                raise RuntimeError(f"unexpected windows: {entries}")
            private_index = entries[-1][0]

    def private_page(state):
        if state.get("incognito") or private_index is None:
            return expect(state, incognito=True, shown="Storage none")
        entries = windows()
        if (len(entries) == 2 and entries[0][7:] == ["Storage kept"]
                and entries[1][0] == private_index and entries[1][7:] == ["Storage none"]):
            return []
        return [f"unexpected storage in private window: {entries}"]

    def paste_into_incognito():
        incognito_window()
        answer = driver.command(f"set-check-clipboard http://{storage}")
        if answer != "ok":
            raise RuntimeError(answer)
        driver.command("action openarc::PasteUrlAsNewTab")
        if not wait(lambda: not expect(driver.state(), incognito=True, command_bar=False), 5):
            raise RuntimeError("could not confirm the private command bar closed")

    def close_incognito():
        state = driver.state()
        if state.get("incognito"):
            driver.command("action openarc::CloseWindow")
        elif private_index is not None and not private_page(state):
            driver.close_system_dialog("Storage none")
        else:
            raise RuntimeError("private window not found")
        if private_index is not None and not wait(lambda: len(windows()) == 1, 15):
            raise RuntimeError("private window stayed open")
        wait(lambda: driver.state().get("incognito") is False, 15)

    def change_profile(directory: str):
        driver.command("pref-flag browser.settings.confirmsProfileMoves 0")
        driver.command(f"space-profile {directory}")
        # Its pages load again there, one of them under the title it had.
        time.sleep(3)

    return [
        # On one of the Space's own tabs: a Favorite stays with the window's profile when the Space moves (the web app
        # steps leave the Red Favorite shown).
        ("profile-space-tab", lambda: driver.command("press-tab Orange"), dict(shown="Orange")),
        # The window's profile keeps the site's value: the second visit reads it.
        ("profile-storage-first", open_location(storage), dict(shown=lambda title: (title or "").startswith("Storage"))),
        ("profile-storage-kept", open_location(storage), dict(shown="Storage kept")),
        # An incognito window reads none of it, and a second incognito window none of the first's.
        ("incognito-window", incognito_window, dict(incognito=True)),
        ("incognito-storage", open_location(storage), private_page),
        ("incognito-closed", close_incognito, dict(incognito=False)),
        ("incognito-again", lambda: (incognito_window(), open_location(storage)()), private_page),
        ("incognito-again-closed", close_incognito, dict(incognito=False)),
        ("incognito-paste", paste_into_incognito, private_page),
        ("incognito-paste-closed", close_incognito, dict(incognito=False, command_bar=False)),
        # A Space moved to a profile of its own loads its pages again there: the site reads none of the window
        # profile's data, and the new profile keeps its own.
        ("profile-space", lambda: change_profile("Parity Profile"), dict(shown="Storage none")),
        ("profile-space-storage", open_location(storage), dict(shown="Storage kept")),
        # Ladybird can switch live only when every open Space uses the default profile.
        ("profile-space-restored", lambda: change_profile("Default"), dict(shown="Storage kept")),
    ]


# The fixture's site with a web app manifest (parity/pages/app.html), and its app's window title.
WEB_APP_NAME = "Quill Notes"


def web_app_steps(driver: Driver, open_location) -> list[Step]:
    """Install Current Site as App on Windows and Linux: the page's manifest offers it, the name is asked in the shell's
    dialog, the app gets its folder and a launcher (a Start menu shortcut, a desktop entry), and its own window opens
    in a process of its own; removing it takes both away."""
    site = driver.site
    found: dict[str, str] = {}

    def apps() -> list[list[str]]:
        answer = driver.command("web-apps")
        return [line.split("\t") for line in answer.split("\x1f") if line.count("\t") == 2]

    def installed(state: dict) -> list[str]:
        problems = expect(state, dialog=None)
        listed = apps()
        if len(listed) != 1 or listed[0][1] != WEB_APP_NAME or listed[0][2] == "-":
            return problems + [f"the installed apps are {listed!r}"]
        found["identifier"], found["launcher"] = listed[0][0], listed[0][2]
        # The browser shows another page, so a window of the app's title is the app's own.
        driver.command("press-tab Red")
        if not wait(lambda: driver.system_dialog(WEB_APP_NAME), 40):
            problems.append(f"no window titled {WEB_APP_NAME!r} opened")
        return problems

    def remove():
        driver.close_app_window(WEB_APP_NAME)
        found["removed"] = driver.command(f"web-app-remove {found.get('identifier', '')}")

    def removed(state: dict) -> list[str]:
        problems = [] if found.get("removed") == "ok" else [f"web-app-remove answered {found.get('removed')!r}"]
        if apps():
            problems.append(f"apps left: {apps()!r}")
        return problems

    def ask():
        # The item stays unavailable until the page's manifest has been read.
        wait(lambda: driver.state().get("web_app_installable") is True, 20)
        driver.command("action openarc::InstallCurrentSiteAsApp")

    def asked(state: dict) -> list[str]:
        # Windows can take its time to show the dialog's window.
        if wait(lambda: driver.state().get("dialog") == "Install Site as App", 20):
            return []
        return [f"dialog is {driver.state().get('dialog')!r}"]

    return [
        ("webapp-page", open_location(f"{site}/app.html"), dict(shown=WEB_APP_NAME, web_app_installable=True)),
        ("webapp-asked", ask, asked),
        ("webapp-installed", lambda: driver.key("Return"), installed),
        ("webapp-removed", remove, removed),
    ]


AGENT_ACCESS = "browser.settings.agentAccessEnabled"
AGENT_AUTO_APPROVE = "browser.settings.agentAutoApprove"


def agent_steps(driver: Driver) -> list[Step]:
    """Agents driving the browser through the `openarc` command line (docs/agent-access.md): nothing answers while
    Settings' switch is off; once on, the first request asks the person in the shell's dialog, Allow lets it in, the
    window shows the agent's pill while it acts, and the switch off closes the socket again."""
    site = driver.site
    asked: dict[str, object] = {}

    def unreachable(state: dict) -> list[str]:
        output = driver.agent_cli("tabs")
        return [] if "isn't reachable" in output else [f"openarc tabs answered {output.strip()[:200]!r}"]

    def ask():
        driver.command(f"pref-flag {AGENT_ACCESS} 1")
        # For the socket to open: a request that finds none asks the person nothing.
        time.sleep(1.5)
        asked["request"] = driver.agent_cli_start("tabs")

    def allowed(state: dict) -> list[str]:
        problems = expect(state, dialog=None)
        request = asked.get("request")
        if isinstance(request, subprocess.Popen):
            try:
                asked["output"], _ = request.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                request.kill()
                asked["output"] = "(no answer)"
            asked.pop("request")
        output = str(asked.get("output", ""))
        shown = state.get("shown") or ""
        if not shown or shown not in output:
            problems.append(f"openarc tabs listed {output.strip()[:300]!r}, not {shown!r}")
        return problems

    def open_and_act():
        driver.agent_cli(f"open http://{site}/violet.html?agent=1")
        asked["tabs"] = driver.agent_cli("tabs")
        # Shown first, so the step's picture has the pill over the agent's page.
        tab = next((line.split("\t")[0].split()[-1] for line in str(asked["tabs"]).splitlines()
                    if "violet.html?agent=1" in line and line.split("\t")[0].split()), "")
        driver.agent_cli(f"select {tab}")
        # An action (text typed into the page) shows the pill, which fades 4 s after it.
        asked["acted"] = driver.agent_cli("type parity")
        # Read and pictured at once, before the pill fades.
        asked["pill"] = driver.state().get("agent")
        driver.rest(0.4)
        driver.shot("agent-pill")

    def opened(state: dict) -> list[str]:
        problems = [] if asked.get("pill") else [
            f"no pill after type answered {str(asked.get('acted', '')).strip()[:200]!r}"]
        output = str(asked.get("tabs", ""))
        if "violet.html?agent=1" not in output:
            problems.append(f"no tab of the agent's among {output.strip()[:300]!r}")
        return problems

    def click_and_open():
        def tabs():
            try:
                rows = json.loads(driver.agent_cli("tabs --json"))
            except ValueError as error:
                raise RuntimeError("could not read the agent's tab list") from error
            return {tab["id"]: tab for tab in rows}

        driver.agent_cli(f"navigate http://{site}/agent-click.html")
        driver.agent_cli("dblclick button")
        asked["releases"] = driver.agent_cli("read h1").strip()
        for label, command in (("click", "click"), ("dblclick", "dblclick"), ("opener", "dblclick")):
            before = tabs()
            selector = "explicit" if label == "opener" else "child"
            driver.agent_cli(f"{command} 'a[id={selector}]' --no-changes")
            added = {}

            def collect():
                added.update((key, tab) for key, tab in tabs().items() if key not in before)
                return len(added) > 1

            wait(collect, 4)
            asked[label] = list(added.values())
            for tab in added.values():
                if tab.get("yours"):
                    driver.agent_cli(f"close {tab['id']}")
        evidence = {key: asked[key] for key in ("releases", "click", "dblclick", "opener")}
        (driver.report / "agent-clicks.json").write_text(json.dumps(evidence, indent=2))

    def one_child(state: dict) -> list[str]:
        problems = []
        if asked.get("releases") != "Releases 2":
            problems.append(f"after double click: {asked.get('releases')!r}")
        for method in ("click", "dblclick", "opener"):
            children = asked.get(method, [])
            target = "agent-opener.html" if method == "opener" else "violet.html?child=1"
            if (len(children) != 1 or not children[0].get("yours") or children[0].get("selected")
                    or children[0].get("current") or target not in children[0].get("url", "")):
                problems.append(f"{method}: expected one background child of this agent, got {children!r}")
            elif method == "opener" and children[0].get("title") != "Opener kept":
                problems.append(f"explicit opener: {children[0].get('title')!r}")
        return problems

    def page_title() -> str:
        line = next((line for line in str(driver.agent_cli("tabs")).splitlines()
                     if "engine-input.html" in line), "")
        parts = line.split("\t")
        return parts[1] if len(parts) > 2 else ""

    def snapshot():
        asked["snapshot"] = driver.agent_cli("snapshot -i")

    def snapshot_lists_the_field(state: dict) -> list[str]:
        output = str(asked.get("snapshot", ""))
        ref = next((line.split("[ref=")[1].split("]")[0] for line in output.splitlines()
                    if "textbox" in line and "[ref=" in line), None)
        asked["field"] = ref or ""
        return [] if ref else [f"no field in the snapshot {output.strip()[:300]!r}"]

    def titled(check: Callable[[str], bool], what: str):
        def run(state: dict) -> list[str]:
            title = page_title()
            return [] if check(title) else [f"the page is titled {title!r}, not {what} ({str(asked.get('answer'))[:200]!r})"]
        return run

    def act(command: Callable[[], str]):
        def run():
            asked["answer"] = driver.agent_cli(command())
        return run

    def screenshots():
        asked["webp"] = driver.agent_cli("screenshot")
        asked["png"] = driver.agent_cli("screenshot --format png")

    def screenshots_written(state: dict) -> list[str]:
        problems = []
        for extension in ("webp", "png"):
            output = str(asked.get(extension, "")).strip()
            if not output.endswith(f".{extension}") or "error" in output.lower():
                problems.append(f"{extension} screenshot answered {output[:200]!r}")
        return problems

    return [
        ("agent-off", lambda: driver.command(f"pref-flag {AGENT_ACCESS} 0"), unreachable),
        ("agent-asked", ask, dict(dialog=lambda title: "OpenArc" in (title or ""))),
        ("agent-allowed", lambda: driver.command("dialog-press Allow"), allowed),
        # An action in its tab shows the agent's pill (reading and opening show none).
        ("agent-opened", open_and_act, opened),
        ("agent-heading", lambda: None, dict(agents_heading=True)),
        ("agent-click-link", click_and_open, one_child),
        # The page commands, through the engine's DevTools call (on Windows and Linux its table's page_devtools): an
        # outline with refs, a field filled by its ref, the wheel, a screenshot.
        ("agent-input-page", act(lambda: f"navigate http://{site}/engine-input.html"),
         titled(lambda title: title.startswith("Input"), "the input page")),
        ("agent-snapshot", snapshot, snapshot_lists_the_field),
        ("agent-filled", act(lambda: f"fill '@{asked.get('field', 'e1')}' 'agent text'"),
         titled(lambda title: title.endswith("[agent text]"), "filled")),
        ("agent-scrolled", act(lambda: "scroll 300"),
         titled(lambda title: title.startswith("Input 0,") and not title.startswith("Input 0,0 "), "scrolled")),
        ("agent-screenshot", screenshots, screenshots_written),
        ("agent-handoff", act(lambda: "handoff"), dict(agents_heading=False,
                                                       url=lambda url: "engine-input.html" in (url or ""))),
        ("agent-off-again", lambda: (driver.command(f"pref-flag {AGENT_ACCESS} 0"), driver.rest(1)), unreachable),
    ]


def journey_steps(driver: Driver) -> list[Step]:
    """The regression journeys (`journeys`) in this copy, their presses the shell's own, then once more with the
    system's pointer (left out unless asked for: every press is several calls to the host)."""
    copy = journeys.DriverCopy(driver)
    opened = []

    def open_socket():
        for flag in (AGENT_ACCESS, AGENT_AUTO_APPROVE):
            driver.command(f"pref-flag {flag} 1")
        # The socket opens a moment after the switch.
        if not wait(lambda: "isn't reachable" not in driver.agent_cli("tabs"), 10):
            raise RuntimeError("openarc does not reach the copy")
        opened.append(True)

    def journey(name: str, pointer: bool):
        def run():
            if not opened:
                open_socket()
            journeys.layout_as_new(driver.state(), driver.command)
            if problem := journeys.play(copy, name, f"http://{driver.site}", driver if pointer else None, driver.name):
                raise RuntimeError(problem)
        return run

    return [(prefix + name, journey(name, pointer), dict())
            for prefix, pointer in ((journeys.STEP, False), (journeys.POINTER_STEP, True))
            for name in journeys.names_on(driver.name)]


def engine_steps(driver: Driver, open_location, find) -> list[Step]:
    """The Chrome engine's own: what Chrome's tab helpers do for pages in its hidden browser."""
    site, local = driver.site, driver.local_site
    extension: dict[str, str] = {}

    def extension_listed(state: dict) -> list[str]:
        listed = driver.command("extensions")
        for line in listed.splitlines():
            identifier, _, rest = line.partition(" ")
            if rest.startswith(EXTENSION_NAME):
                extension["id"] = identifier
                return []
        return [f"the extensions are {listed!r}"]

    def button_id() -> str:
        return f"browser.extensions.pinned.{extension.get('id')}"

    def pin():
        # Pin, as the extension's menu does, then the toolbar over the page, whose buttons always show.
        if "id" in extension:
            driver.command(f"pin-extension {extension['id']}")
            driver.command("action openarc::ToggleSiteToolbar")
            if driver.name == "windows":
                # An occluded window can defer layout until its next input. Give the shell
                # focus before asking for the newly pinned button's screen coordinates.
                driver.take_keyboard()

    def pinned(state: dict) -> list[str]:
        if "id" not in extension:
            return ["no extension to pin"]
        answer = driver.command(f"anchor {button_id()}")
        return [] if not answer.startswith("error") else [f"no toolbar button: {answer}"]

    def press_button():
        # A real click on the button, through the system. The pointer rests on it first, as a hand's does: in the
        # sidebar's address row the button is there only under the pointer, from the next frame on.
        answer = driver.command(f"anchor {button_id()}")
        if not answer.startswith("error"):
            x, y, width, height, scale = (float(value) for value in answer.split())
            place = (x + width / 2, y + height / 2, scale)
            driver.person_move(*place)
            driver.rest(0.5)
            driver.person_click(*place)

    def popup_ran(state: dict) -> list[str]:
        # The popup shows, saw this page as the active tab, and told the page through the service worker.
        return expect(state, extension_popup=True, shown=lambda title: "popup self" in (title or ""))

    def open_dialogs():
        # The extension's own page, whose buttons bring up Chrome's dialogs about it.
        open_location(f"chrome-extension://{extension.get('id')}/dialogs.html")()

    def ask(button: str | float, asked: str):
        """Presses the page's button for one of Chrome's dialogs, named or by its height in the page. The keys then go to
        the dialog: without one over the page, as when it came up over Chrome's hidden window, they reach the page and
        its title stays."""
        def run():
            driver.click_page(0.6, {"upper": 0.3, "lower": 0.75}.get(button, button))
            wait(lambda: driver.state().get("shown") == asked, 5)
            # Chrome takes no answer in the dialog's first half second.
            time.sleep(0.9)
        return run

    def accept(button: str, asked: str):
        # The dialog opens on Cancel; its other button is a Tab away.
        return lambda: (ask(button, asked)(), driver.key("Tab"), driver.key("space"))

    def kept_file_steps() -> list[Step]:
        """A file the person chose before, which the site asks for again on its next visit: without Chrome's question over
        the page that request had no answer, nor had any later one. On Linux linux_wayland_extensions_check.py asks:
        the desktop portal of this check's bus shows no dialogs."""
        if driver.name != "windows":
            return []

        # A site of its own: Chrome keeps the file for a site while any of its pages is there.
        address = STORE.replace("store", "files") + "/files.html"

        def visit():
            driver.take_keyboard()
            driver.command("action openarc::NewTab")
            wait(lambda: driver.state().get("command_bar") is True, 5)
            driver.rest(1.0)
            driver.type_text(address)
            driver.key("Return")
            wait(lambda: address in (driver.state().get("url") or ""), 3)

        def keep():
            driver.click_page(0.6, 0.3)
            if not wait(driver.file_dialog, 10):
                raise RuntimeError("no file dialog shows")
            driver.choose_file(driver.upload_file())
            driver.rest(1)

        def leave():
            driver.command("action openarc::CloseTab")
            driver.rest(1)

        kept = dict(shown="File kept parity-upload.txt")
        left = dict(shown=lambda title: not (title or "").startswith(("File", "Access")))
        return [
            ("files-page", visit, dict(shown="Files ready")),
            ("file-kept", keep, kept),
            # The plain question. From its answer on Chrome keeps what the site has for the next visit: the leave to
            # write, and the file itself once it is chosen again.
            ("file-access-first", accept("lower", "Access asked"), dict(shown="Access granted")),
            ("file-kept-again", keep, kept),
            ("files-page-left", leave, left),
            ("files-page-again", visit, dict(shown="Files ready")),
            ("file-access-asked", ask("lower", "Access asked"), dict(shown="Access asked")),
            ("file-access-dismissed", lambda: driver.key("Escape"), dict(shown="Access prompt")),
            ("files-page-closed", leave, left),
        ]

    def device_steps() -> list[Step]:
        steps: list[Step] = []
        for at, (name, error) in enumerate((("USB", "NotFoundError"), ("Serial", "NotFoundError"), ("HID", "none"),
                                            ("Bluetooth", "NotFoundError"))):
            # Web Bluetooth is off in Chrome on Linux.
            if name == "Bluetooth" and driver.name == "linux":
                continue
            step = f"device-{name.lower()}"
            steps += [(f"{step}-asked", ask(at / 4 + 0.12, f"{name} asked"), dict(shown=f"{name} asked")),
                      (f"{step}-refused", lambda: driver.key("Escape"), dict(shown=f"{name} refused {error}"))]
        return steps

    def both(*titles_wanted: str):
        def check(state: dict) -> list[str]:
            have = titles(state)
            return [f"no tab {title!r} among {have!r}" for title in titles_wanted if title not in have]
        return check

    def credential_kept(state: dict) -> list[str]:
        return expect(state, password=None)

    def sign_in(user: str, password: str):
        def run():
            driver.type_text(user)
            driver.key("Tab")
            driver.type_text(password)
            driver.key("Return")
        return run

    def print_dialog_shown(state: dict) -> list[str]:
        if not wait(lambda: driver.system_dialog("Print"), 15):
            return ["no print dialog"]
        driver.system_dialog_shot("Print", "print-dialog-system")
        return []

    # Chrome titles its dialog in App Language, English in a check, though the Windows laptop's is Russian.
    cast_title = "Cast tab"

    def cast_dialog_shown(state: dict) -> list[str]:
        if not wait(lambda: driver.system_dialog(cast_title), 10):
            return ["no Cast dialog"]
        driver.rest(2)
        driver.system_dialog_shot(cast_title, "cast-dialog-system")
        return []

    def close_cast_dialog() -> None:
        if driver.system_dialog(cast_title):
            driver.close_system_dialog(cast_title)
        driver.refuse_listening()

    def handle() -> tuple[float, ...] | None:
        answer = driver.command("anchor browser.devtools.handle")
        return None if answer.startswith("error") else tuple(float(value) for value in answer.split())

    def right_click_handle():
        found = handle()
        if found:
            x, y, width, height, scale = found
            driver.right_click_point(x + width / 2, y + height / 2, scale)

    def choose(downs: int):
        def run():
            for _ in range(downs):
                driver.key("Down")
                driver.rest(0.2)
            driver.key("Return")
        return run

    def handle_lies(vertical: bool):
        """The handle along the tools' inner edge: 5 pt across, a row over bottom tools or a column beside others."""
        def check(state: dict) -> list[str]:
            found = handle()
            if not found:
                return ["no handle"]
            _, _, width, height, _ = found
            across, along = (height, width) if vertical else (width, height)
            problems = expect(state, menu=None, devtools_docked=1)
            if round(across) != 5 or along < 100:
                problems.append(f"the handle is {width:.0f} by {height:.0f}")
            return problems
        return check

    held: dict[str, float] = {}

    def drag_handle():
        found = handle()
        if found:
            x, y, width, height, scale = found
            held["x"] = x
            driver.drag_point((x + width / 2, y + height / 2), (x + width / 2 - 120, y + height / 2), scale)

    def handle_moved(state: dict) -> list[str]:
        found = handle()
        if not found or "x" not in held:
            return ["no handle"]
        moved = held["x"] - found[0]
        return [] if 100 <= moved <= 140 else [f"the handle moved {moved:.0f} pt, not 120"]

    def site_settings(name: str, *wanted: str):
        def check(state: dict) -> list[str]:
            listed = driver.command("site-settings").split("; ")
            missing = [row for row in wanted if row not in listed]
            if missing:
                return [f"the site's settings are {listed!r}"]
            driver.window_shot("Site Control Center", name)
            return []
        return check

    def site_settings_without(*kinds: str):
        def check(state: dict) -> list[str]:
            listed = driver.command("site-settings").split("; ")
            left = [row for row in listed if row.split(" ")[0] in kinds]
            return [f"the site's settings still list {left!r}"] if left else []
        return check

    seen_alone: list[str] = []

    def open_tools_watched():
        seen_alone.clear()
        driver.command("action openarc::ShowDeveloperTools")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            seen_alone.extend(title for title in driver.tools_windows_shown() if title not in seen_alone)
            if driver.state().get("devtools_docked"):
                # Half a second more, in case they come out of the window again.
                deadline = min(deadline, time.monotonic() + 0.5)
            time.sleep(POLL)

    def tools_never_alone(state: dict) -> list[str]:
        problems = expect(state, devtools_docked=1)
        if seen_alone:
            problems.append(f"the tools showed on their own as {seen_alone!r}")
        return problems

    def click_tools_close():
        # The frontend's close button: the last of its main toolbar's buttons, at the tools' top right. An infobar of
        # the frontend's (DevTools offering the system's language, on a Windows of another language) can sit above
        # the toolbar: its own close button goes first, and the toolbar comes up to the top.
        for right, down in [(14, 13), (25, 18), (14, 13)]:
            answer = driver.command("devtools-frame")
            if answer.startswith("none"):
                return
            x, y, width, height, scale = (float(value) for value in answer.split())
            driver.click_point(x + width - right, y + down, scale)
            driver.rest(1.5)

    def handle_menu(state: dict) -> list[str]:
        menu = state.get("menu") or []
        wanted = ["Dock to Right", "Dock to Bottom", "Dock to Left", "Undock into Separate Window"]
        return [] if [item for item in menu if item != "-"] == wanted else [f"the menu is {menu!r}"]

    # The run's own title, so an earlier run's notification in the system's history does not count; no spaces, which
    # the typed address would carry escaped.
    notice = f"Parity-notice-{int(time.time())}"

    def notified(state: dict) -> list[str]:
        problems = expect(state, permission=None, shown="Notification shown")
        if notice not in (state.get("notifications") or []):
            problems.append(f"the shell posted {state.get('notifications')!r}")
        return problems + driver.system_notification(notice) + driver.hidden_browser()

    def renderer_named(state: dict) -> list[str]:
        renderers = driver.command("renderers")
        shown = state.get("shown") or ""
        named = any(shown in entry.partition(" ")[2].split(", ") for entry in renderers.split("; "))
        return [] if shown and named else [f"no renderer names {shown!r}: {renderers!r}"]

    return [
        ("hidden-browser", lambda: None, lambda state: driver.hidden_browser()),
        ("extension-listed", lambda: None, extension_listed),
        ("extension-content", open_location(f"{local}/engine-extension.html"),
         dict(shown=lambda title: (title or "").startswith("Extension tabs") and " self" in title)),
        ("extension-pinned", pin, pinned),
        ("extension-button", press_button, popup_ran),
        # A click elsewhere in the window closes the popup, as it closes a popover.
        ("extension-popup-closed", driver.take_keyboard, dict(extension_popup=False)),
        ("toolbar-hidden", lambda: driver.command("action openarc::ToggleSiteToolbar"), dict(extension_popup=False)),
        # Chrome's own dialogs about an extension: the store's install prompt, a permission it asks for, its removal.
        ("extension-store", open_location(f"{STORE}/extension-store.html"), dict(shown="Store ready")),
        ("extension-install-asked", ask("upper", "Install asked"), dict(shown="Install asked")),
        ("extension-install-refused", lambda: driver.key("Escape"), dict(shown="Install refused user_cancelled")),
        ("extension-install-accepted", accept("upper", "Install asked"), dict(shown="Install accepted")),
        ("extension-dialogs", open_dialogs, dict(shown="Dialogs ready")),
        ("extension-permission-asked", ask("upper", "Permission asked"), dict(shown="Permission asked")),
        ("extension-permission-refused", lambda: driver.key("Escape"), dict(shown="Permission refused")),
        ("extension-permission-granted", accept("upper", "Permission asked"), dict(shown="Permission granted")),
        ("extension-removal-asked", ask("lower", "Removal asked"), dict(shown="Removal asked")),
        ("extension-removal-refused", lambda: driver.key("Escape"), dict(shown="Removal refused")),
        # Chrome's pickers of devices, over the page and not on the address bar of Chrome's hidden window.
        ("devices-page", open_location(f"{site}/devices.html"), dict(shown="Devices ready")),
        *device_steps(),
        *kept_file_steps(),
        ("find-page", open_location(f"{site}/article.html"), dict(shown=lambda title: (title or "").startswith("A Long"))),
        ("find-matches", find("posuere"), dict(find_bar=True, find_matches=lambda count: (count or 0) >= 2)),
        ("find-matches-closed", lambda: driver.key("Escape"), dict(find_bar=False)),
        ("opener-page", open_location(f"{site}/engine-opener.html"), dict(shown="Opener")),
        ("opener-child", lambda: driver.click_page(0.6, 0.5), both("Child with opener", "Opener answered")),
        ("permission-page", open_location(f"{site}/engine-permission.html"), dict(shown="Permissions")),
        ("permission-asked", lambda: driver.click_page(0.6, 0.5),
         dict(permission=lambda text: "windowManagement" in (text or ""))),
        ("permission-allowed", lambda: driver.command("permission allow"),
         dict(permission=None, shown="Window management granted")),
        ("permission-asked-again", lambda: driver.click_page(0.6, 0.5),
         dict(permission=lambda text: "notifications" in (text or ""))),
        ("permission-blocked", lambda: driver.command("permission block"),
         dict(permission=None, shown="Notifications denied")),
        # The site's own settings in the site control center: the answers Chrome remembered, then camera and
        # JavaScript set from the panel's menus, read back from the engine.
        ("site-settings-listed", lambda: (driver.command("action openarc::OpenExtensions"), driver.rest(1)),
         site_settings("site-settings-listed", "windowmanagement allow", "notifications block")),
        ("site-settings-closed", lambda: driver.key("Escape"), dict(shown="Notifications denied")),
        ("site-settings-changed", lambda: (driver.command("site-setting camera allow"),
                                           driver.command("site-setting javascript block"),
                                           driver.command("action openarc::OpenExtensions"), driver.rest(1)),
         site_settings("site-settings-changed", "camera allow", "javascript block", "notifications block")),
        ("site-settings-reset", lambda: (driver.key("Escape"), driver.command("site-setting camera ask"),
                                         driver.command("site-setting javascript allow"),
                                         # A journey on this page is asked again.
                                         driver.command("site-setting windowmanagement ask")),
         site_settings_without("camera", "javascript", "windowmanagement")),
        # A site's notification is the system's own, posted by the shell under OpenArc's name (no popup of Chrome's
        # shows), and a click on it shows the page's tab and runs the page's click handler. The site's own origin
        # blocked notifications above, so these run on the same pages at 127.0.0.1.
        ("notify-page", open_location(f"{local}/engine-notify.html?title={notice}"),
         dict(shown="Notify")),
        ("notify-asked", lambda: driver.click_page(0.6, 0.5),
         dict(permission=lambda text: "notifications" in (text or ""))),
        ("notify-shown", lambda: driver.command("permission allow"), notified),
        ("notify-clicked", lambda: (driver.command("press-tab Green"), driver.rest(1),
                                    driver.command(f"notification-click {notice}")),
         dict(shown="Notification clicked")),
        ("password-page", open_location(f"{site}/engine-login.html"), dict(shown="Sign in")),
        ("password-save-asked", lambda: driver.click_page(0.35, 0.2),
         dict(shown="Signed in", password=lambda text: (text or "").startswith("save ") and USERNAME in text)),
        ("password-saved", lambda: driver.command("password save"), credential_kept),
        ("password-fill-asked", open_location(f"{site}/engine-login.html"),
         dict(password=lambda text: (text or "").startswith("fill ") and USERNAME in text)),
        ("password-filled", lambda: driver.command("password fill"), dict(shown=f"Sign in filled {USERNAME}")),
        # A second sign-in for the site is kept beside the first; both are offered, and the one chosen fills.
        ("password-other-page", open_location(f"{site}/engine-login.html?user={OTHER_USERNAME}"), dict(shown="Sign in")),
        ("password-other-save-asked", lambda: driver.click_page(0.35, 0.2),
         dict(shown="Signed in", password=lambda text: (text or "").startswith("save ") and OTHER_USERNAME in text)),
        ("password-other-saved", lambda: driver.command("password save"), credential_kept),
        ("password-both-offered", open_location(f"{site}/engine-login.html"),
         dict(password=lambda text: (text or "").startswith("fill ") and USERNAME in text and OTHER_USERNAME in text)),
        ("password-other-filled", lambda: driver.command("password fill 1"),
         dict(shown=f"Sign in filled {OTHER_USERNAME}")),
        *password_settings_steps(driver),
        *standard_key_steps(driver, open_location),
        document_download(driver, open_location, "download"),
        *download_open_steps(driver, open_location),
        *held_download_steps(driver, open_location),
        *shell_ui_steps(driver, open_location),
        # The built-in blocker: an ad picture and a tracker fail to load, and the lists' hiding style hides an ad slot.
        ("blocker", open_location(f"{site}/engine-blocked.html"),
         dict(shown="Blocker ad blocked tracker blocked slot hidden")),
        # A web sign-in's callback and an app's link go to the shell; the page stays.
        ("handover-page", open_location(f"{site}/engine-handover.html"), dict(shown="Hand over")),
        ("handover-sign-in", lambda: driver.click_page(0.6, 0.25),
         dict(shown="Hand over", handed_over=lambda url: (url or "").startswith("openarc-auth://callback"))),
        ("handover-app-link", lambda: driver.click_page(0.6, 0.8),
         dict(shown="Hand over", handed_over=lambda url: (url or "").startswith("openarc-parity-app:"))),
        # The Fullscreen API: the page takes the window, and Escape in the page gives it back.
        ("fullscreen-page", open_location(f"{site}/engine-fullscreen.html"),
         dict(shown="Fullscreen out", page_fullscreen=False)),
        ("fullscreen-in", lambda: driver.click_page(0.6, 0.5), dict(shown="Fullscreen in", page_fullscreen=True)),
        ("fullscreen-escape", lambda: driver.key("Escape"), dict(shown="Fullscreen out", page_fullscreen=False)),
        # What a page plays: off screen it gets a mini player, whose button pauses it through the Media Session.
        ("media-page", open_location(f"{site}/engine-media.html"), dict(shown="Media")),
        ("media-playing", lambda: driver.click_page(0.6, 0.5), dict(shown="Media playing")),
        ("mini-player", lambda: driver.command("press-tab Red"),
         dict(shown="Red", mini_players=lambda rows: "Media playing playing" in (rows or []))),
        # The pointer onto the player's tab icon and off again: its tooltip's hover runs inside the window's own
        # update, which once aborted the app.
        ("mini-player-tab-hover", lambda: (driver.command("hover browser.mini-player.tab."), time.sleep(0.6),
                                           driver.command("hover off")),
         dict(shown="Red", mini_players=lambda rows: "Media playing playing" in (rows or []))),
        ("mini-player-paused", lambda: driver.command("mini-player-play-pause"),
         dict(mini_players=lambda rows: "Media playing paused" in (rows or []))),
        ("mini-player-back", lambda: driver.command("press-tab Media playing"),
         dict(shown="Media playing", mini_players=[])),
        # The task manager names each renderer by its tabs: the engine tells each page's renderer.
        ("renderer-names", lambda: None, renderer_named),
        # A page's beforeunload asks in the shell's dialog before a reload: Escape stays, Return reloads.
        ("beforeunload-page", open_location(f"{site}/engine-beforeunload.html"), dict(shown="Before unload")),
        ("beforeunload-armed", lambda: driver.click_page(0.6, 0.5), dict(shown="Armed")),
        ("beforeunload-asked", lambda: driver.command("action openarc::Reload"), dict(dialog=lambda title: bool(title))),
        ("beforeunload-stayed", lambda: driver.key("Escape"), dict(dialog=None, shown="Armed")),
        ("beforeunload-asked-again", lambda: driver.command("action openarc::Reload"),
         dict(dialog=lambda title: bool(title))),
        ("beforeunload-reloaded", lambda: driver.key("Return"), dict(dialog=None, shown="Before unload")),
        # An HTTP sign-in (Basic) asks in the shell's form: a wrong pair asks again, the test account signs in. The
        # endpoint and its account are the run's own (parity/pages/auth_server.py).
        ("http-auth-page", open_location(f"openarc-parity.localhost:{AUTH_PORT}/"), dict(dialog="Sign in")),
        ("http-auth-wrong", sign_in("nobody", "wrong"), dict(dialog="Sign in")),
        ("http-auth-right", sign_in(AUTH_USER, AUTH_PASSWORD), dict(dialog=None, shown="Signed in by HTTP")),
        # Print: the system's print dialog comes up for the page (Chrome's basic printing), and Cancel closes it.
        ("print-page", open_location(f"{site}/green.html"), dict(shown="Green")),
        ("print-dialog", lambda: driver.command("action openarc::PrintPage"), print_dialog_shown),
        ("print-cancelled", lambda: driver.close_system_dialog("Print"),
         lambda state: ["the print dialog still shows"] if driver.system_dialog("Print") else []),
        # View ▸ Cast: Chrome's Cast dialog ("Cast tab") over the page, searching for devices (none on the host), and
        # Escape closes it. A page still loading would close it too.
        ("cast-page", open_location(f"{site}/video.html"), dict(shown="Video playing")),
        ("cast-dialog", lambda: driver.command("action openarc::CastPage"), cast_dialog_shown),
        ("cast-closed", close_cast_dialog,
         lambda state: ["the Cast dialog still shows"] if driver.system_dialog(cast_title) else []),
        # Developer Tools dock beside the page, in Chrome's own window made a child of the shell's; the same command
        # closes them.
        ("devtools-page", open_location(f"{site}/article.html"),
         dict(shown=lambda title: (title or "").startswith("A Long"))),
        ("devtools-docked", lambda: driver.command("action openarc::ShowDeveloperTools"), dict(devtools_docked=1)),
        # Their handle on the inner edge: its menu docks them to another side and back, a drag widens them.
        ("devtools-handle-menu", right_click_handle, handle_menu),
        ("devtools-handle-bottom", choose(2), handle_lies(vertical=True)),
        ("devtools-handle-menu-again", right_click_handle, handle_menu),
        ("devtools-handle-right", choose(1), handle_lies(vertical=False)),
        ("devtools-handle-dragged", drag_handle, handle_moved),
        ("devtools-closed", lambda: driver.command("action openarc::ShowDeveloperTools"), dict(devtools_docked=0)),
        # Opened again: the engine hands the window over before it shows, so it never shows on its own; docked, it
        # shows the frontend's close button at the toolbar's end, which closes it.
        ("devtools-again", open_tools_watched, tools_never_alone),
        ("devtools-close-button", click_tools_close, dict(devtools_docked=0)),
        ("sandbox", lambda: None, lambda state: driver.sandbox()),
    ]


def standard_key_steps(driver: Driver, open_location) -> list[Step]:
    """Windows' and Linux's browser keys (`ui::standard_keys`), pressed in a page: the shell's own act once the page
    leaves them alone, a key the page takes stays its own, and the keys kept from pages go to the shell."""
    site = driver.site
    in_page = lambda name: lambda: (driver.page_shortcut(0.6, 0.5, name), driver.rest(1.0))  # noqa: E731

    # History handles Escape itself, e.g. after the click in page_shortcut selects a row. Test the
    # browser's unhandled Escape on the fixture that only consumes Ctrl+P, including in a filtered run.
    keys_page = f"{site}/engine-keys.html"

    def on_keys_page(state: dict) -> bool:
        return state.get("url") == f"http://{keys_page}" and state.get("shown") in ("Keys", "Keys kept ctrl+p")

    def downloads():
        if not on_keys_page(driver.state()):
            open_location(keys_page)()
            if not wait(lambda: on_keys_page(driver.state()), 8):
                raise RuntimeError("the keys page did not open before Ctrl+J")
        in_page("ctrl+j")()

    def downloads_state(library):
        def check(state):
            problems = [] if on_keys_page(state) else ["the keys page is not shown"]
            if "library" not in state:
                return problems + ["the window did not report its Library state"]
            return problems + expect(state, library=library)
        return check

    def tab_titles(state: dict) -> list[str]:
        return [row for row in titles(state) if row]

    seen: dict[str, object] = {}

    def remember(state: dict) -> list[str]:
        seen["shown"] = state.get("shown")
        seen["rows"] = len(tab_titles(state))
        return []

    def closed_history(state: dict) -> list[str]:
        if not (state.get("url") or "").endswith("/engine-keys.html"):
            return ["Ctrl+W did not return to the keys page"]
        return remember(state)

    def restored_history(state: dict) -> list[str]:
        if (state.get("url") or "").rstrip("/") != "openarc://history":
            return ["Ctrl+Shift+T did not restore History"]
        rows = len(tab_titles(state))
        return [] if rows == (seen.get("rows") or 0) + 1 else [f"rows {rows}, {seen.get('rows')} before"]

    return [
        ("keys-red", open_location(f"{site}/red.html"), dict(shown="Red")),
        ("keys-page", open_location(keys_page), dict(shown="Keys")),
        # The page's own Ctrl+P: no print dialog.
        ("keys-page-keeps-ctrl-p", in_page("ctrl+p"), dict(shown="Keys kept ctrl+p")),
        # Ctrl+S hides and shows the sidebar from the page, as ⌘S does on the Mac; the page never sees it.
        ("keys-ctrl-s-hides-sidebar", in_page("ctrl+s"), dict(sidebar=False, shown="Keys kept ctrl+p")),
        ("keys-ctrl-s-shows-sidebar", in_page("ctrl+s"), dict(sidebar=True)),
        # Alt+Left and Alt+Right go back and forward from the page.
        ("keys-alt-left", in_page("alt+Left"), dict(url=lambda url: (url or "").endswith("/red.html"))),
        ("keys-alt-right", in_page("alt+Right"), dict(url=lambda url: (url or "").endswith("/engine-keys.html"))),
        # F12 opens the page's Developer Tools beside it, Ctrl+H the History, Ctrl+J the Downloads.
        ("keys-f12", in_page("F12"), dict(devtools_docked=lambda count: (count or 0) >= 1)),
        ("keys-f12-closed", lambda: driver.command("action openarc::ShowDeveloperTools"), dict(devtools_docked=0)),
        ("keys-ctrl-h", in_page("ctrl+h"), dict(url=lambda url: (url or "").startswith("openarc://history"))),
        ("keys-ctrl-w", in_page("ctrl+w"), closed_history),
        # Ctrl+Shift+T brings back the tab Ctrl+W closed.
        ("keys-ctrl-shift-t", in_page("ctrl+shift+t"), restored_history),
        # Ctrl+PageDown and Ctrl+PageUp switch tabs from the page.
        ("keys-ctrl-page-down", lambda: (remember(driver.state()), in_page("ctrl+Next")()),
         lambda state: [] if state.get("shown") != seen.get("shown") else ["the same tab shows"]),
        ("keys-ctrl-page-up", in_page("ctrl+Prior"),
         lambda state: [] if state.get("shown") == seen.get("shown") else [f"{state.get('shown')!r} shows"]),
        ("keys-ctrl-j", downloads, downloads_state("Downloads")),
        ("keys-ctrl-j-closed", lambda: (driver.key("Escape"), driver.release_front()), downloads_state(None)),
    ]


def download_open_steps(driver: Driver, open_location) -> list[Step]:
    """A click on a finished download: an archive or a disk image goes to the system's app (the run's log takes the
    request instead, nothing unpacks or mounts), a video opens in the file viewer over the window. Space previews
    nothing here: Quick Look is the Mac's."""
    site = driver.site
    answers: dict[str, str] = {}

    def finished(name: str):
        def check(state: dict) -> list[str]:
            items = [item for item in state.get("download_items") or [] if item.startswith(f"{name} ")]
            if not items:
                return [f"no {name} among {state.get('download_items')!r}"]
            return [] if items[-1].split(" ", 2)[1] == "Complete" else [f"{name} is {items[-1]}"]
        return check

    def click(name: str):
        def run():
            answers[name] = driver.command(f"download-click {name}")
        return run

    def to_system(name: str):
        def check(state: dict) -> list[str]:
            problems = [] if answers.get(name) == "system" else [f"the click answered {answers.get(name)!r}"]
            if not wait(lambda: any(line.endswith(name) for line in driver.system_opened()), 5):
                problems.append(f"no open request for {name}: {driver.system_opened()!r}")
            viewer = driver.command("file-viewer")
            return problems + ([] if viewer == "none" else [f"the viewer shows {viewer!r}"])
        return check

    def in_viewer(state: dict) -> list[str]:
        problems = [] if answers.get("clip.webm") == "viewer" else [f"the click answered {answers.get('clip.webm')!r}"]
        viewer = driver.command("file-viewer")
        if not viewer.startswith("shown clip.webm ") or "file:" not in viewer:
            problems.append(f"the viewer shows {viewer!r}")
        if any(line.endswith("clip.webm") for line in driver.system_opened()):
            problems.append("clip.webm went to the system's app too")
        return problems

    def viewer_closed(state: dict) -> list[str]:
        closed = wait(lambda: driver.command("file-viewer") == "none", 5)
        return [] if closed else [f"the viewer stayed: {driver.command('file-viewer')!r}"]

    def no_space_preview(state: dict) -> list[str]:
        armed = answers.get("space")
        driver.command("download-unhover")
        return [] if armed == "none" else [f"Space would preview {armed!r}"]

    def hover():
        answers["space"] = driver.command("download-hover archive.zip")

    return [
        ("download-archive", open_location(f"{site}/download-archive.html"), finished("archive.zip")),
        ("download-disk-image", open_location(f"{site}/download-disk-image.html"), finished("Installer.dmg")),
        ("download-video", open_location(f"{site}/download-video.html"), finished("clip.webm")),
        ("download-open-archive", click("archive.zip"), to_system("archive.zip")),
        ("download-open-disk-image", click("Installer.dmg"), to_system("Installer.dmg")),
        ("download-open-video", click("clip.webm"), in_viewer),
        # Escape with the pointer over the viewer's bar: over the page, the engine's page keeps it, as in a tab.
        ("download-viewer-closed", lambda: (driver.hover_page(0.5, 0.04), driver.key("Escape")), viewer_closed),
        ("download-space-none", hover, no_space_preview),
    ]


def held_download_steps(driver: Driver, open_location) -> list[Step]:
    """Files Chrome holds until the shell's question is answered: one over plain http, from a name that is not this
    computer's own to Chrome (`PLAIN_HOST_RULE`), and on Windows a kind of file that could harm the computer. The
    answer drops or finishes it."""
    def steps(names: tuple[str, ...], address: str, file: str) -> list[Step]:
        question = dict(dialog=f"Download {file}?")

        def answered(state_wanted: str):
            def check(state: dict) -> list[str]:
                if state.get("dialog") is not None:
                    return [f"the dialog shows {state['dialog']!r}"]
                items = [item for item in state.get("download_items") or [] if item.startswith(f"{file} ")]
                states = [item.split(" ", 2)[1] for item in items]
                problems = [] if state_wanted in states and "InProgress" not in states else [f"{file} is {items!r}"]
                path = f"{driver.downloads_folder}{chr(92) if chr(92) in driver.downloads_folder else '/'}{file}"
                if driver.downloaded(path) != (state_wanted == "Complete"):
                    problems.append(f"{path} on disk: {driver.downloaded(path)}")
                return problems
            return check

        def answer(button: str):
            return lambda: driver.command(f"dialog-press {button}")

        asks = open_location(address)
        return [(name, *step) for name, step in zip(names, (
            (asks, question), (answer("Cancel"), answered("Canceled")),
            (asks, question), (answer("Download"), answered("Complete"))), strict=True)]

    plain = f"http://{PLAIN_HOST}:{driver.site.rsplit(':', 1)[1]}/plain.zip"
    held = steps(("download-plain-asks", "download-plain-cancelled", "download-plain-asks-again",
                  "download-plain-saved"), plain, "plain.zip")
    if driver.name == "windows":
        held += steps(("download-harmful-asks", "download-harmful-cancelled", "download-harmful-asks-again",
                       "download-harmful-saved"), f"{driver.site}/harmful.ini", "harmful.ini")
    return held


def input_method_steps(driver: Driver, open_location) -> list[Step]:
    """An input method's composition in a Chrome page (`engine-ime.html`, whose title follows the field's composition
    events): Chrome's own input method path, through DevTools' `Input.imeSetComposition` and `Input.insertText` (the
    renderer's marked text and its commit), then the system's. Linux: ibus's pinyin through XIM on the run's display
    types 你好 marked, Space commits it, and ibus is told the caret's place for its candidates. Windows: the emoji panel
    (Win+.) inserts its first emoji through the text services, placed at the caret (no input method with a
    composition is installed on the laptop)."""
    site = driver.site

    def title_is(phase: str, check=lambda text: True):
        def matches(title):
            title = title or ""
            if not title.startswith(f"IME {phase} [") or not title.endswith("]"):
                return False
            return check(title[len(f"IME {phase} ["):-1])
        return dict(shown=matches)

    def devtools(method: str, params: str):
        def run():
            driver.command(f"page-devtools {method} {params}")
            driver.rest(1)
        return run

    steps: list[Step] = [
        ("ime-page", open_location(f"{site}/engine-ime.html"), title_is("idle")),
        ("ime-devtools-composing", lambda: (driver.click_page(0.45, 0.25), driver.rest(0.5),
                                            devtools("Input.imeSetComposition",
                                                     '{"text":"한","selectionStart":1,"selectionEnd":1}')()),
         title_is("composing", lambda text: text == "한")),
        ("ime-devtools-committed", devtools("Input.insertText", '{"text":"한"}'),
         title_is("committed", lambda text: text == "한")),
    ]
    if driver.name == "linux":
        def candidates_at_caret(state: dict) -> list[str]:
            # engine-ime.html positions its border-box textarea relative to the page viewport.
            spot = driver.ime_spot()
            state["ime_spot"] = spot
            if spot is None:
                return ["IBus reported no screen position for the caret"]
            frame = state.get("page_frame")
            if not frame or len(frame) != 4:
                return ["no page frame for the IME field"]
            left, top, _, _ = driver.window()
            scale = float(driver.command("over-pages").partition(";")[0])
            x, y, width, height = frame
            x1, x2 = [left + (x + width * fraction) * scale for fraction in (0.10, 0.60)]
            y1, y2 = [top + (y + height * fraction) * scale for fraction in (0.08, 0.38)]
            state["ime_field_bounds"] = (x1, y1, x2, y2)
            if not (x1 <= spot[0] < x2 and y1 <= spot[1] < y2):
                return [f"IBus position {spot} outside the field {state['ime_field_bounds']}"]
            return []

        def composing(state: dict) -> list[str]:
            return expect(state, **title_is("composing", lambda text: text.startswith("한") and len(text) > 1)) or \
                candidates_at_caret(state)

        steps += [
            ("ime-pinyin-composing", lambda: driver.ime_compose(0.45, 0.25, "nihao"), composing),
            ("ime-pinyin-committed", driver.ime_commit, title_is("committed", lambda text: text == "한你好")),
        ]
    elif driver.name == "windows":
        steps += [
            ("ime-emoji-panel", lambda: driver.emoji_panel(0.45, 0.25),
             title_is("committed", lambda text: text.startswith("한") and any(ord(c) > 0x2000 for c in text[1:]))),
        ]
    return steps


def capture_steps(driver: Driver, open_location) -> list[Step]:
    """Capture… on a Chrome page: the overlay over the page with the page's gray picture, a part outlined (a drag over
    it on Linux, the control file's outline on Windows, where the check's posted input reaches only the browser
    window), the card with the part where it was outlined and its Send To menu, the part's picture from the engine
    (DevTools' screenshot of the part), Save to Library, and Escape closing the card."""
    site = driver.site
    written: dict[str, str] = {}

    def outline():
        if driver.name == "linux":
            # From the article's top left part, dragged across, as a person outlines it.
            driver.drag_page((0.35, 0.2), (0.7, 0.45))
        else:
            driver.command("capture-outline 0.1 0.1 0.5 0.3")
        driver.rest(2)

    def picture(state: dict) -> list[str]:
        problems = expect(state, capture_card=True, capture_overlay=False)
        if problems:
            return problems
        shell_path, host_path = driver.data_file("capture-part.png")
        answer = driver.command(f"capture-card write {shell_path}")
        if answer != "ok":
            return [f"capture-card write: {answer}"]
        head = driver.host_file_head(host_path)
        written["head"] = head
        return [] if "89504e47" in head else [f"the part's picture is not a PNG ({head!r})"]

    return [
        ("capture-page", open_location(f"{site}/article.html"), dict(shown=lambda title: (title or "").startswith("A Long"))),
        ("capture-overlay", lambda: (driver.command("action openarc::CaptureArea"), driver.rest(2.5)),
         dict(capture_overlay=True, capture_card=False)),
        # It lies on the page as a part of the window: the system's frame would drop a shadow around the page.
        *([("capture-overlay-frame", lambda: None, lambda state: driver.popup_problems())]
          if driver.frames_popups() else []),
        ("capture-card", outline, picture),
        ("capture-library", lambda: driver.command("capture-card library"), dict(capture_card=True)),
        ("capture-closed", lambda: (driver.key("Escape"), driver.rest(1)), dict(capture_card=False, capture_overlay=False)),
        ("capture-cancel-overlay", lambda: (driver.command("action openarc::CaptureArea"), driver.rest(2)),
         dict(capture_overlay=True)),
        ("capture-cancelled", lambda: (driver.key("Escape"), driver.rest(1)), dict(capture_overlay=False, capture_card=False)),
    ]


def manual_pip_steps(driver: Driver, open_location) -> list[Step]:
    """Use the menu command on the shown tab. The page observes events but never requests Picture in Picture."""
    def case(mode: str) -> list[Step]:
        prefix = f"pip-manual-{mode}"
        url = f"{driver.site}/pip-manual.html?{mode}"
        sent = set()

        def check(stage: str, state: dict) -> list[str]:
            active = stage == "entered"
            problems = expect(state, shown=f"{mode} {stage} {mode}", url=f"http://{url}", command_bar=False)
            if stage != "ready" and stage not in sent:
                problems.append(f"{stage} skipped: prior state was not confirmed")
            status = driver.command("picture-in-picture")
            if status != ("yes" if active else "no"):
                problems.append(f"picture-in-picture: {status!r}")
            rows = state.get("pip_controls")
            if active:
                if not rows or len(rows) != 1 or rows[0].split()[-2:] != [mode, "attached"]:
                    problems.append(f"expected one attached {mode} window, saw {rows!r}")
                frame = driver.command("pip-frame")
                if not re.fullmatch(r"-?\d+ -?\d+ [1-9]\d* [1-9]\d*", frame):
                    problems.append(f"no visible video frame: {frame!r}")
                return driver.pip_shot(f"{prefix}-enter-window", problems)
            elif rows != []:
                problems.append(f"unexpected controls: {rows!r}")
            elif stage == "left" and driver.command("pip-frame") != "none":
                problems.append("hidden controls remain after Back to Tab")
            return problems

        def enter():
            # As in pip-controls-shown, give the page a real gesture. Stay on this tab for the whole case.
            if not check("ready", driver.state()):
                driver.click_page(0.6, 0.5)
                if not check("ready", driver.state()):
                    driver.command("action openarc::TogglePictureInPicture")
                    sent.add("entered")

        def leave():
            # Back to Tab cannot open a second window if the original request failed.
            if "entered" in sent and driver.command("picture-in-picture") == "yes":
                driver.command("pip-press backToTab")
                sent.add("left")

        return [
            (f"{prefix}-ready", open_location(url), lambda state: check("ready", state)),
            (f"{prefix}-enter", enter, lambda state: check("entered", state)),
            (f"{prefix}-back", leave, lambda state: check("left", state)),
        ]

    return case("playing") + case("paused")


def pip_controls_steps(driver: Driver, open_location) -> list[Step]:
    """Picture in Picture's own controls over the Chrome engine's video window, as on the Mac: the shell's controls
    window over it (Chrome's own hidden), play and pause, ten seconds on, the window moved and kept inside its screen,
    and Back to Tab, which closes the window and shows the tab."""
    site = driver.site
    seen: dict[str, str] = {}

    def controls(*words: str):
        def check(state: dict) -> list[str]:
            rows = state.get("pip_controls") or []
            if len(rows) != 1 or not all(word in rows[0] for word in words):
                return [f"the controls are {rows!r}, not one with {words!r}"]
            return []
        return check

    def picture_in_picture(wanted: str):
        def check(state: dict) -> list[str]:
            answer = driver.command("picture-in-picture")
            return [] if answer == wanted else [f"Picture in Picture is {answer!r}, not {wanted!r}"]
        return check

    def remember_frame(state: dict) -> list[str]:
        problems = controls("attached")(state)
        seen["frame"] = driver.command("pip-frame")
        if seen["frame"] == "none":
            problems.append("no frame for the video window")
        return driver.pip_shot("pip-controls-shown-window", problems)

    def moved_inside(state: dict) -> list[str]:
        before, after = seen.get("frame", "none"), driver.command("pip-frame")
        if after == "none" or after == before:
            return [f"the video window stayed at {after!r} (was {before!r})"]
        x, y, width, height = (float(part) for part in after.split())
        return [] if x >= 0 and y >= 0 else [f"the video window went off its screen: {after}"]

    return [
        ("pip-controls-page", open_location(f"{site}/video.html"), dict(shown=lambda title: bool(title))),
        ("pip-controls-shown", lambda: (driver.click_page(0.6, 0.5), driver.rest(1.5),
                                        driver.command("action openarc::TogglePictureInPicture"), driver.rest(3)),
         remember_frame),
        ("pip-controls-play", lambda: driver.command("pip-press playPause"),
         lambda state: driver.pip_shot("pip-controls-play-window", controls("playing")(state))),
        ("pip-controls-pause", lambda: driver.command("pip-press playPause"), controls("paused")),
        ("pip-controls-seek", lambda: driver.command("pip-press seekBy 10"), controls("attached")),
        ("pip-controls-moved", lambda: driver.command("pip-move -5000 -5000"), moved_inside),
        ("pip-controls-back", lambda: driver.command("pip-press backToTab"),
         lambda state: picture_in_picture("no")(state) + (
             [] if not state.get("pip_controls") else [f"controls left: {state.get('pip_controls')!r}"])),
    ]


def engine_session(driver, state):
    """Compare stable IDs and addresses, including hidden tabs. A title is neither unique nor stable."""
    sections = ("favorites", "pinned", "tabs")
    if not isinstance(state, dict) or not state.get("space") or not state.get("url") or not all(
            isinstance(state.get(key), list) for key in sections):
        raise RuntimeError("missing session snapshot during engine switch")
    try:
        data = json.loads(driver.command("engine-session"))
        tabs = data["tabs"]
        pages = {tab["id"]: tab["engine"] for tab in tabs}
        selected = data["selected"]
        if not selected or selected not in pages or len(pages) != len(tabs) or not all(pages):
            raise ValueError("missing or duplicate tab")
        if next(tab["url"] for tab in tabs if tab["id"] == selected) != state["url"]:
            raise ValueError("shown address changed during snapshot")
        records = tuple((tab["id"], tab["space"], tab["url"], tab["placement"],
                         tab["folder"], tab["rank"]) for tab in tabs)
        snapshot = (data["space"], state["space"], selected, records, *(len(state[key]) for key in sections))
        return snapshot, data["active"], pages[selected], pages
    except (KeyError, TypeError, ValueError) as error:
        raise RuntimeError("invalid engine session") from error


def verify_engine(driver, state, wanted, previous=None):
    try:
        current, active, selected, pages = engine_session(driver, state)
    except RuntimeError as error:
        return [str(error)]
    problems = []
    if active != wanted:
        problems.append(f"active engine is {active!r}, expected {wanted}")
    if selected != wanted:
        problems.append(f"selected tab has no live page on {wanted}")
    if any(engine is not None and engine != wanted for engine in pages.values()):
        problems.append(f"some live pages are not on {wanted}")
    if previous is not None and current != previous:
        problems.append("selected tab, Space or tab records changed across engine switch")
    return problems


def history_view_steps(driver: Driver, open_location, prefix: str) -> list[Step]:
    """A matching URL or a placeholder title alone cannot prove that History is usable."""
    site = driver.site

    def visit():
        # The page opens with its search focused; a click on the sidebar would take the keyboard from it.
        driver.type_text("blue.html")
        driver.key("Return")

    def back():
        # From the page as a person presses it: Ladybird on Windows does not see Alt in a posted key.
        driver.page_shortcut(0.6, 0.5, "alt+Left")
        driver.rest(1.0)
        driver.release_front()

    history = dict(shown="History", command_bar=False, url=lambda url: (url or "").rstrip("/") == "openarc://history")
    return [
        (prefix + "history-source", open_location(f"{site}/blue.html"), dict(shown="Blue")),
        (prefix + "history-next", open_location(f"{site}/green.html"), dict(shown="Green")),
        (prefix + "openarc-page", open_location("openarc://history"), history),
        (prefix + "history-visit", visit, dict(shown="Blue", url=f"http://{site}/blue.html")),
        (prefix + "history-back", back, history),
        (prefix + "history-forward", lambda: driver.key("alt+Right"), dict(shown="Blue", url=f"http://{site}/blue.html")),
    ]


def ladybird_steps(driver: Driver, open_location, find) -> list[Step]:
    """Ladybird beside the Chrome engine (docs/engine-switching.md): the tabs move to it at their address and back, and
    its pages do what the Mac app's Ladybird pages do: the app's openarc:// pages, find, kept sign-ins, dialogs, the
    permission prompt, downloads into the run's folder, the built-in blocker, a web sign-in's callback, fullscreen."""
    site = driver.site
    before = None

    def switch(key: str):
        def run():
            nonlocal before
            before = engine_session(driver, driver.state())[0]
            if driver.command(f"engine {key}", timeout=60) != f"live {key}":
                raise RuntimeError(f"could not switch to {key} live")
        return run

    def all_on(key: str):
        return lambda state: verify_engine(driver, state, key, before)

    def shown_on_ladybird(title: str):
        def check(state: dict) -> list[str]:
            problems = expect(state, shown=title) if isinstance(title, str) else []
            shown = state.get("shown") or ""
            if callable(title) and not title(shown):
                problems.append(f"shown is {shown!r}")
            return problems + verify_engine(driver, state, "ladybird")
        return check

    def history(state: dict) -> list[str]:
        answer = driver.command("page-devtools-answer")
        try:
            snapshot = json.loads(answer)
            index = snapshot["currentIndex"]
            if isinstance(index, int) and index >= 0:
                current = snapshot["entries"][index]
                if current["url"] == state["url"] and current["title"] == "Blue":
                    return []
        except (ValueError, KeyError, IndexError, TypeError):
            pass
        return [f"unexpected Ladybird history for {state.get('url')!r}: {answer!r}"]

    tabs_before_download = None

    def direct_download():
        nonlocal tabs_before_download
        tabs_before_download = driver.state().get("tabs")
        driver.take_keyboard()
        driver.command("action openarc::NewTab")
        driver.rest(1)
        driver.type_text(f"http://127.0.0.1:{AUTH_PORT}/direct.txt")
        driver.key("Return")

    def direct_download_finished(state: dict) -> list[str]:
        problems = expect(state, tabs=tabs_before_download, command_bar=False)
        if tabs_before_download is None:
            problems.append("missing tab list before the download")
        path = next((item.split(" ", 2)[2] for item in state.get("download_items") or []
                     if item.startswith("direct.txt Complete ")), None)
        if not path or not path.startswith(driver.downloads_folder) or not driver.downloaded(path):
            problems.append(f"missing direct download: {state.get('download_items')!r}")
        return problems

    def menu_items(*items: str):
        def check(state: dict) -> list[str]:
            menu = state.get("menu")
            if menu is None:
                return ["no menu shows"]
            return [f"no {item!r} in the menu {menu!r}" for item in items if item not in menu]
        return check

    def printed(state: dict) -> list[str]:
        return [] if driver.printed_pdf() else [f"no PDF of the page in {driver.downloads_folder}"]

    def file_steps() -> list[Step]:
        """The file input's button, at its start: on Windows the system's file dialog, where the path goes into its
        name field; on Linux with no desktop session (Xvfb) the shell asks for the file's path."""
        chosen = dict(dialog=None, shown="File parity-upload.txt")
        if driver.name == "windows":
            return [
                ("ladybird-file", lambda: driver.click_page(0.39, 0.826),
                 lambda state: [] if wait(driver.file_dialog, 10) else ["no file dialog shows"]),
                ("ladybird-file-chosen", lambda: (driver.choose_file(driver.upload_file()), driver.rest(1)), chosen),
            ]
        return [
            ("ladybird-file", lambda: driver.click_page(0.39, 0.826), dict(dialog=lambda title: "File" in (title or ""))),
            ("ladybird-file-chosen", lambda: (driver.type_text(driver.upload_file()), driver.key("Return")), chosen),
        ]

    def input_steps() -> list[Step]:
        """Windows: a touchpad's fractions of a notch scroll the page continuously, both ways; text and links dragged
        from another app drop on the page through OLE; an input method's composition shows in the text field as its
        marked text (the Korean input method, where installed: G K S compose 한, Space commits it)."""
        if driver.name != "windows":
            return []

        def scrolled(axis: int):
            def check(state: dict) -> list[str]:
                shown = state.get("shown") or ""
                head = shown.split(" [", 1)[0]
                try:
                    position = [int(part) for part in head.removeprefix("Input ").split(",")]
                except ValueError:
                    return [f"shown is {shown!r}"]
                return [] if 0 < position[axis] < 120 else [f"scrolled to {position} by a third of a notch ({shown!r})"]
            return check

        def field(text: str):
            return dict(shown=lambda title: (title or "").startswith("Input ") and (title or "").endswith(f"[{text}]"))

        def field_ending(text: str):
            return dict(shown=lambda title: (title or "").startswith("Input ") and (title or "").endswith(f"{text}]"))

        # Windows has the input method only with Korean among the person's languages. Elsewhere the injected steps below
        # cover the page's side.
        korean = [
            ("ladybird-ime-composing", lambda: driver.ime_compose(0.45, 0.25, "71,75,83"), field("dropped한")),
            ("ladybird-ime-committed", lambda: driver.ime_commit("space"), field("dropped한 ")),
        ] if driver.has_korean_input() else []

        link = f"http://{site}/blue.html"
        return [
            ("ladybird-input-page", open_location(f"{site}/engine-input.html"),
             shown_on_ladybird(lambda title: title.startswith("Input 0,0"))),
            ("ladybird-wheel-fraction", lambda: driver.wheel_delta(0.6, 0.75, -40), scrolled(1)),
            ("ladybird-wheel-sideways", lambda: driver.wheel_delta(0.6, 0.75, 40, sideways=True), scrolled(0)),
            # One word: a space does not survive the hop into the desktop session's task.
            ("ladybird-drop-text", lambda: driver.drag_in(0.45, 0.25, "dropped"), field("dropped")),
            *korean,
            # The same composition handed to the page window as the input method leaves it, through the host's test
            # hook: the path from the window's composition to the page's marked text, with no Korean input method.
            ("ladybird-ime-injected-composing", lambda: driver.ime_inject(0.45, 0.25, "가", ""), field_ending("가")),
            ("ladybird-ime-injected-committed", lambda: driver.ime_inject(0.45, 0.25, "", "나"), dict(shown=lambda title: (title or "").startswith("Input ") and (title or "").endswith("나]")
                                                  and "가" not in (title or ""))),
            ("ladybird-drop-link", lambda: driver.drag_in(0.6, 0.75, link, link), shown_on_ladybird("Blue")),
        ]

    return [
        ("ladybird-switch", switch("ladybird"), all_on("ladybird")),
        ("ladybird-page", open_location(f"{site}/blue.html"), shown_on_ladybird("Blue")),
        ("ladybird-history", lambda: driver.command("page-devtools Page.getNavigationHistory {}"), history),
        ("ladybird-shortcut", lambda: driver.page_shortcut(0.6, 0.5, "ctrl+t"), dict(command_bar=True)),
        ("ladybird-shortcut-closed", lambda: (driver.key("Escape"), driver.release_front()), dict(command_bar=False)),
        *history_view_steps(driver, open_location, "ladybird-"),
        ("ladybird-direct-download", direct_download, direct_download_finished),
        ("ladybird-internal-page", open_location("openarc://extensions"),
         shown_on_ladybird(lambda title: "Ladybird" in title)),
        ("ladybird-find-page", open_location(f"{site}/article.html"),
         shown_on_ladybird(lambda title: title.startswith("A Long"))),
        ("ladybird-find", find("posuere"), dict(find_bar=True, find_matches=lambda count: (count or 0) >= 2)),
        ("ladybird-find-closed", lambda: driver.key("Escape"), dict(find_bar=False)),
        # The sign-in the Chrome engine's steps kept is offered on Ladybird's page and fills its form.
        ("ladybird-password-fill-asked", open_location(f"{site}/engine-login.html"),
         dict(password=lambda text: (text or "").startswith("fill ") and USERNAME in text)),
        ("ladybird-password-filled", lambda: driver.command("password fill"), dict(shown=f"Sign in filled {USERNAME}")),
        ("ladybird-dialog-page", open_location(f"{site}/engine-dialog.html"), shown_on_ladybird("Dialogs")),
        ("ladybird-dialog-confirm", lambda: driver.click_page(0.6, 0.5), dict(dialog=lambda title: bool(title))),
        ("ladybird-dialog-prompt", lambda: driver.key("Return"), dict(dialog=lambda title: bool(title))),
        ("ladybird-dialog-answered", lambda: driver.key("Return"), dict(dialog=None, shown="Confirmed parity")),
        ("ladybird-permission-page", open_location(f"{site}/engine-notifications.html"),
         shown_on_ladybird("Notifications")),
        ("ladybird-permission-asked", lambda: driver.click_page(0.6, 0.5),
         dict(permission=lambda text: "notifications" in (text or ""))),
        # Block cancels Ladybird's request, as in the Mac app: Ladybird keeps no answer of its own, so the page reads
        # its permission as still to ask.
        ("ladybird-permission-blocked", lambda: driver.command("permission block"),
         dict(permission=None, shown="Notifications default")),
        document_download(driver, open_location, "ladybird-download"),
        ("ladybird-blocker", open_location(f"{site}/engine-blocked.html"),
         dict(shown=lambda title: (title or "").startswith("Blocker ad blocked tracker blocked"))),
        ("ladybird-handover-page", open_location(f"{site}/engine-handover.html"), shown_on_ladybird("Hand over")),
        ("ladybird-handover-sign-in", lambda: driver.click_page(0.6, 0.25),
         dict(handed_over=lambda url: (url or "").startswith("openarc-auth://callback"))),
        ("ladybird-fullscreen-page", open_location(f"{site}/engine-fullscreen.html"),
         dict(shown="Fullscreen out", page_fullscreen=False)),
        ("ladybird-fullscreen-in", lambda: driver.click_page(0.6, 0.5), dict(shown="Fullscreen in", page_fullscreen=True)),
        ("ladybird-fullscreen-escape", lambda: driver.key("Escape"), dict(shown="Fullscreen out", page_fullscreen=False)),
        *input_steps(),
        # What the shell shows for a Ladybird page: its select lists, colour and file inputs, context menu, prints and
        # Developer Tools.
        ("ladybird-controls-page", open_location(f"{site}/engine-controls.html"), shown_on_ladybird("Controls")),
        ("ladybird-select", lambda: driver.click_page(0.6, 0.17), menu_items("Apple", "    Pear")),
        ("ladybird-select-chosen", lambda: (driver.key("Down"), driver.key("Down"), driver.rest(0.3), driver.key("Return")),
         dict(menu=None, shown="Selected Pear")),
        ("ladybird-colour", lambda: driver.click_page(0.6, 0.5), dict(dialog=lambda title: "Colour" in (title or ""))),
        ("ladybird-colour-chosen", lambda: (driver.key("ctrl+a"), driver.type_text("#00ff00"), driver.key("Return")),
         dict(dialog=None, shown="Colour #00ff00")),
        *file_steps(),
        ("ladybird-context-menu", lambda: driver.right_click_page(0.9, 0.5), menu_items("Back", "Reload", "Inspect")),
        ("ladybird-context-menu-closed", lambda: driver.key("Escape"), dict(menu=None)),
        ("ladybird-print", lambda: driver.command("action openarc::PrintPage"), printed),
        ("ladybird-devtools", lambda: driver.command("action openarc::ShowDeveloperTools"),
         dict(dialog=lambda title: "Developer Tools" in (title or ""))),
        ("ladybird-devtools-closed", lambda: driver.key("Return"), dict(dialog=None)),
        ("ladybird-back", switch("chrome"), all_on("chrome")),
    ]


def shell_ui_steps(driver: Driver, open_location) -> list[Step]:
    """What the shell draws over pages on Windows and Linux, where a page is a window that covers the shell's own
    drawing: context menus (a page's from the engine, a row's), page and app dialogs, the tab switcher from a page
    with the keyboard."""
    site = driver.site
    previous: dict[str, str] = {}

    def menu_has(*items: str):
        def check(state: dict) -> list[str]:
            menu = state.get("menu")
            if menu is None:
                return ["no menu shows"]
            return [f"no {item!r} in the menu {menu!r}" for item in items if item not in menu]
        return check

    def choose_in_menu(title: str, *, from_bottom: bool = False):
        # Traverse the enabled end of the menu. Back and Forward may be disabled at the top.
        menu = [item for item in (driver.state().get("menu") or []) if item != "-"]
        if title not in menu:
            raise RuntimeError(f"no {title!r} in the menu {menu!r}")
        if from_bottom:
            menu.reverse()
        for _ in range(menu.index(title) + 1):
            driver.key("Up" if from_bottom else "Down")
            driver.rest(0.2)
        driver.key("Return")

    green_before = 0

    def reopen_link_menu():
        nonlocal green_before
        green_before = (driver.state().get("tabs") or []).count("Green")
        driver.right_click_page(0.6, 0.5)

    def link_in_window(state: dict) -> list[str]:
        windows = driver.command("windows").split("; ")
        if len(windows) != 2:
            return [f"expected the source and the new window, got {windows}"]
        return expect(state, shown="Green", incognito=False, command_bar=False, menu=None)

    def close_link_window():
        problems = link_in_window(driver.state())
        if problems:
            raise RuntimeError(str(problems))
        driver.command("action openarc::CloseWindow")

    def link_in_source(state: dict) -> list[str]:
        # The peer must receive the new tab before it can share its own snapshot.
        # Loading Green in a second renderer alone does not prove the tab survived.
        if len(driver.command("windows").split("; ")) != 1:
            return ["the link window did not close"]
        return expect(state, shown="Peek", incognito=False,
                      tabs=lambda tabs: (tabs or []).count("Green") == green_before + 1)

    def right_click_row(title: str):
        def run():
            # The steps before may have loaded another page in that tab (a location opens in the tab shown): then a
            # row of another tab.
            state = driver.state()
            tabs = state.get("tabs") or []
            tab = next((tab for tab in tabs if tab.startswith(title)), None) or \
                next((tab for tab in tabs if tab and tab != state.get("shown")), None)
            answer = driver.command(f"tab-anchor {tab or title}")
            if answer.startswith("error"):
                raise RuntimeError(answer)
            x, y, width, height, scale = (float(value) for value in answer.split())
            driver.right_click_point(x + width / 2, y + height / 2, scale)
        return run

    def note_shown():
        previous["shown"] = driver.state().get("shown") or ""

    def switched(state: dict) -> list[str]:
        problems = expect(state, menu=None)
        if state.get("shown") == previous.get("shown"):
            problems.append(f"Control-Tab left {state.get('shown')!r} shown")
        return problems

    def control_tab_from_page():
        driver.click_page(0.6, 0.5)
        driver.rest(0.5)
        note_shown()
        driver.control_tab_held()

    def switcher_over_page(state: dict) -> list[str]:
        # Held: the switcher shows over the page; where Control can't be held, it has already chosen.
        if state.get("switcher") or state.get("shown") != previous.get("shown"):
            return []
        return ["no tab switcher shows"]

    archive = "Archive — Default"

    def close_archive():
        if not driver.system_dialog(archive):
            raise RuntimeError("missing Archive window after cancelling Clear Archive")
        driver.close_system_dialog(archive)

    def archive_closed(state: dict) -> list[str]:
        if driver.system_dialog(archive):
            return ["the Archive window still covers the page"]
        return expect(state, library=None, dialog=None)

    return [
        ("page-menu-page", open_location(f"{site}/blue.html"), dict(shown="Blue")),
        ("page-menu", lambda: driver.right_click_page(0.6, 0.5), menu_has("Back", "Reload", "View Page Source", "Inspect")),
        ("page-menu-chosen", lambda: choose_in_menu("View Page Source", from_bottom=True),
         dict(menu=None, url=lambda url: (url or "").startswith("view-source:"))),
        # A link's menu lays out the window's items first, as the Mac app's does.
        ("page-menu-link-page", open_location(f"{site}/peek.html"), dict(shown="Peek")),
        ("page-menu-link", lambda: driver.right_click_page(0.6, 0.5),
         menu_has("Open Link in New Tab", "Open Link in New Window", "Open Link in Split View",
                  "Open Link in Small Window", "Copy Link Address")),
        ("page-menu-link-closed", lambda: driver.key("Escape"), dict(menu=None)),
        ("page-menu-link-reopen", reopen_link_menu, menu_has("Open Link in New Window")),
        ("page-menu-link-window", lambda: choose_in_menu("Open Link in New Window"), link_in_window),
        ("page-menu-link-source", close_link_window, link_in_source),
        ("page-menu-video-page", open_location(f"{site}/video.html"), dict(shown="Video playing")),
        ("page-menu-video", lambda: driver.right_click_page(0.5, 0.5),
         menu_has("Loop", "Show All Controls", "Picture in Picture", "Copy Video Frame", "Save Video Frame As…")),
        ("page-menu-video-controls", lambda: choose_in_menu("Show All Controls"), dict(menu=None)),
        # Chrome stores the user's override separately from the page's controls attribute.
        ("page-menu-video-pause", lambda: driver.click_page(0.5, 0.5), dict(shown="Video paused")),
        ("page-menu-video-resume", lambda: driver.click_page(0.5, 0.5), dict(shown="Video playing")),
        # An image's: Capture Image… opens the picture in the capture card over the page.
        ("page-menu-image-page", open_location(f"{site}/image.html"), dict(shown="Image")),
        ("page-menu-image", lambda: driver.right_click_page(0.5, 0.5),
         menu_has("Open Image in New Tab", "Save Image As…", "Capture Image…", "Copy Image", "Copy Image Address")),
        ("page-menu-capture-image", lambda: choose_in_menu("Capture Image…"), dict(menu=None, capture_card=True)),
        ("page-menu-capture-closed", lambda: driver.key("Escape"), dict(capture_card=False)),
        ("row-menu", right_click_row("Orange"), menu_has("Copy Link", "Pin Tab", "Archive Tab")),
        ("row-menu-closed", lambda: driver.key("Escape"), dict(menu=None)),
        ("restore-choices", lambda: driver.command("action openarc::RestoreData"), dict(dialog="Restore Data")),
        ("restore-confirm", lambda: driver.command("dialog-press Restore"),
         dict(dialog=lambda title: (title or "").startswith("Go back to "))),
        ("restore-back", lambda: driver.command("dialog-press Cancel"), dict(dialog="Restore Data")),
        ("restore-cancelled", lambda: driver.command("dialog-press Cancel"), dict(dialog=None)),
        ("display-share-page", open_location(f"{site}/display-share.html"), dict(shown="Request screen sharing")),
        ("display-share-choices", lambda: driver.click_page(0.5, 0.5),
         dict(dialog=lambda title: title == "Share your screen with " + site.split(":")[0])),
        ("display-share-cancelled", lambda: driver.command("dialog-press Cancel"),
         dict(dialog=None, shown="NotAllowedError")),
        ("dialog-page", open_location(f"{site}/engine-dialog.html"), dict(shown="Dialogs")),
        ("dialog-confirm", lambda: driver.click_page(0.6, 0.5), dict(dialog=lambda title: "says" in (title or ""))),
        ("dialog-prompt", lambda: driver.key("Return"), dict(dialog=lambda title: "says" in (title or ""))),
        ("dialog-answered", lambda: driver.key("Return"), dict(dialog=None, shown="Confirmed parity")),
        # An app's question: Clear Archive asks first; Escape answers Cancel.
        ("app-dialog", lambda: driver.command("action openarc::ClearArchive"),
         dict(dialog=lambda title: bool(title))),
        ("app-dialog-cancelled", lambda: driver.key("Escape"), dict(dialog=None)),
        ("app-dialog-library-closed", close_archive, archive_closed),
        # The pointer over a link: its address in the pill at the page's bottom corner, over the page.
        ("link-status-page", open_location(f"{site}/peek.html"), dict(shown="Peek")),
        ("link-status", lambda: (driver.hover_page(0.6, 0.45), driver.rest(0.3), driver.hover_page(0.62, 0.5)),
         dict(link_status=lambda text: (text or "").endswith("green.html"))),
        # A page that does nothing on a click, which takes the keyboard.
        ("switcher-page", open_location(f"{site}/article.html"), dict(shown=lambda title: title.startswith("A Long"))),
        ("switcher-from-page", control_tab_from_page, switcher_over_page),
        ("switcher-chosen", driver.release_control, switched),
        # An extension's side panel beside the page, as its toolbar action opens it (run by name: the run then
        # loads that extension instead of the smoke test's).
        *([("side-panel", lambda: driver.command(f"open-extension {SIDE_PANEL_ID}"), dict(side_panel=True))]
          if getattr(driver, "side_panel", False) else []),
    ]


def webview_scenario(driver: Driver) -> list[Step]:
    """The system's web view (WebView2, WebKitGTK) as the engine pages open on: the WebKit engine's place on Windows
    and Linux, beside the launch's Chromium engine. Its pages, find, a page a page opens, the shell's location prompt,
    a download into the run's folder, the shell's dialogs and context menu, the built-in blocker, a switch to the
    Chrome engine and back."""
    site = driver.site

    def open_location(address: str):
        def run():
            driver.take_keyboard()
            driver.command("action openarc::OpenLocation")
            wait(lambda: driver.state().get("command_bar") is True, 5)
            driver.rest(1.0)
            driver.key("ctrl+a")
            driver.type_text(address)
            driver.key("Return")
            # The page that shows answers the step's condition only once it is the one asked for.
            place = address.split("://")[-1].rstrip("/")
            wait(lambda: place in (driver.state().get("url") or ""), 3)
        return run

    def find(text: str):
        def run():
            driver.take_keyboard()
            driver.command("action openarc::FindInPage")
            wait(lambda: driver.state().get("find_bar") is True, 5)
            driver.rest(1.0)
            driver.type_text(text)
        return run

    switching_from = None

    def engines(wanted: str):
        return lambda state: verify_engine(driver, state, wanted, switching_from)

    def both(*titles_wanted: str):
        def check(state: dict) -> list[str]:
            return [f"no tab {title!r} among {titles(state)!r}" for title in titles_wanted if title not in titles(state)]
        return check

    local = driver.local_site

    def make_boost():
        # A Boost for the site of the page shown, from its editor's code, then the page again.
        driver.command("edit-boost")
        driver.rest(1.5)
        driver.command("boost-css body { background: rgb(1, 2, 3) !important; }")
        driver.rest(1.0)
        driver.key("Escape")
        driver.rest(0.5)
        driver.command("action openarc::Reload")

    def page_devtools(method: str, params: str = "{}"):
        def run():
            driver.command(f"page-devtools {method} {params}")
        return run

    def devtools_answer(*wanted: str):
        def check(state: dict) -> list[str]:
            answer = "pending"
            for _ in range(20):
                answer = driver.command("page-devtools-answer")
                if answer != "pending":
                    break
                driver.rest(0.5)
            return [] if all(part in answer for part in wanted) else [f"DevTools answered {answer!r}"]
        return check

    def zoomed(state: dict) -> list[str]:
        level = driver.command("zoom-level")
        return [] if level.startswith(("0.", "1.", "2.")) and float(level) > 0.5 else [f"zoom level {level}"]

    def actual_size(state: dict) -> list[str]:
        level = driver.command("zoom-level")
        return [] if level in ("0.000", "-0.000") else [f"zoom level after reset {level}"]

    def print_dialog_shown(state: dict) -> list[str]:
        if not wait(lambda: driver.system_dialog("Print"), 15):
            return ["no print dialog"]
        # The shell keeps answering while the dialog shows.
        try:
            driver.command("engines")
        except RuntimeError:
            return ["the shell does not answer while the dialog shows"]
        return []

    def picture_in_picture(wanted: str):
        def check(state: dict) -> list[str]:
            answer = driver.command("picture-in-picture")
            return [] if answer == wanted else [f"Picture in Picture is {answer!r}, not {wanted!r}"]
        return check

    def shortcut_from_page():
        driver.page_shortcut(0.6, 0.5, "ctrl+t")

    def to_chromium():
        nonlocal switching_from
        switching_from = engine_session(driver, driver.state())[0]
        answer = driver.command("engine chrome")
        if answer == "relaunch chrome":
            driver.restart_with_preferences()
        elif answer != "live chrome":
            raise RuntimeError(f"Chromium switch failed: {answer}")

    return [
        ("window", lambda: None, dict(shown=lambda title: bool(title), sidebar=True)),
        ("webview-active", lambda: None, engines("webkit")),
        ("webview-page", open_location(f"{site}/article.html"), dict(shown=lambda title: (title or "").startswith("A Long"))),
        *([("webview-geometry", lambda: None, driver.webview_geometry)] if driver.name == "linux" else []),
        ("find-matches", find("posuere"), dict(find_bar=True, find_matches=lambda count: (count or 0) >= 2)),
        ("find-matches-closed", lambda: driver.key("Escape"), dict(find_bar=False)),
        # The profile's Chromium extensions run in WebView2's pages (WebKitGTK runs none): the smoke test extension's
        # content script asks its service worker for the tabs and puts the answer in the title.
        *([("webview-extension", open_location(f"{local}/engine-extension.html"),
            dict(shown=lambda title: (title or "").startswith("Extension tabs")))] if driver.name == "windows" else []),
        ("opener-page", open_location(f"{site}/engine-opener.html"), dict(shown="Opener")),
        ("opener-child", lambda: driver.click_page(0.6, 0.5), both("Child with opener", "Opener answered")),
        ("location-page", open_location(f"{site}/engine-location.html"), dict(shown="Location")),
        ("location-asked", lambda: driver.click_page(0.6, 0.5),
         dict(permission=lambda text: "location" in (text or ""))),
        # The page's answer comes from the system's location service, which on a host without a position gives up
        # only after its own timeout (Linux' GeoClue: about 27 s).
        ("location-allowed", lambda: (driver.command("permission allow"),
                                      wait(lambda: driver.state().get("shown") != "Location asked", 40)),
         dict(permission=None, shown=lambda title: title in ("Location granted", "Location error 2"))),
        document_download(driver, open_location, "download"),
        ("download-library", lambda: driver.command("action openarc::ViewDownloads"), dict(library="Downloads")),
        ("download-library-closed", lambda: driver.command("action openarc::ViewLibrary"), dict(library=None)),
        ("blocker", open_location(f"{site}/engine-blocked.html"),
         dict(shown="Blocker ad blocked tracker blocked slot hidden")),
        # A site's Boost in the page and in a frame of another site's page.
        ("boost-page", open_location(f"{local}/engine-boost.html"),
         dict(shown=lambda title: (title or "").startswith("Boost "))),
        ("boost-made", make_boost, dict(shown="Boost rgb(1, 2, 3)")),
        ("boost-in-frame", open_location(f"{site}/engine-frame.html"), dict(shown="Frame rgb(1, 2, 3)")),
        # The window's shortcuts reach the shell from a page that has the keyboard.
        ("shortcut-from-page", shortcut_from_page, dict(command_bar=True)),
        ("shortcut-closed", lambda: (driver.key("Escape"), driver.release_front()), dict(command_bar=False)),
        # The app's own pages, the page's source, zoom, and the agent's DevTools methods.
        *history_view_steps(driver, open_location, ""),
        ("view-source", open_location(f"view-source:http://{site}/blue.html"),
         dict(url=lambda url: (url or "").startswith("view-source:"))),
        ("zoom-page", open_location(f"{site}/article.html"), dict(shown=lambda title: (title or "").startswith("A Long"))),
        ("zoom-in", lambda: (driver.command("action openarc::ZoomIn"), driver.command("action openarc::ZoomIn")), zoomed),
        ("zoom-reset", lambda: driver.command("action openarc::ZoomToActualSize"), actual_size),
        ("devtools-evaluate", page_devtools("Runtime.evaluate", '{"expression":"6*7"}'), devtools_answer("42")),
        ("devtools-screenshot", page_devtools("Page.captureScreenshot"), devtools_answer('"data":"iVBOR')),
        ("devtools-history", page_devtools("Page.getNavigationHistory"), devtools_answer('"currentIndex"', '"entries"')),
        ("devtools-insert-text", lambda: (driver.click_page(0.55, 0.19), page_devtools(
            "Input.insertText", '{"text":"typed by the agent"}')()), devtools_answer("{}")),
        # What a page plays: off screen it gets a mini player, whose button pauses it through the Media Session.
        ("media-page", open_location(f"{site}/engine-media.html"), dict(shown="Media")),
        ("media-playing", lambda: driver.click_page(0.6, 0.5), dict(shown="Media playing")),
        ("mini-player", lambda: driver.command("press-tab Red"),
         dict(shown="Red", mini_players=lambda rows: "Media playing playing" in (rows or []))),
        # The pointer onto the player's tab icon and off again: its tooltip's hover runs inside the window's own
        # update, which once aborted the app.
        ("mini-player-tab-hover", lambda: (driver.command("hover browser.mini-player.tab."), time.sleep(0.6),
                                           driver.command("hover off")),
         dict(shown="Red", mini_players=lambda rows: "Media playing playing" in (rows or []))),
        ("mini-player-paused", lambda: driver.command("mini-player-play-pause"),
         dict(mini_players=lambda rows: "Media playing paused" in (rows or []))),
        ("mini-player-back", lambda: driver.command("press-tab Media playing"),
         dict(shown="Media playing", mini_players=[])),
        # Picture in Picture of the page's video (the step's picture shows its window), and back.
        ("pip-video", open_location(f"{site}/video.html"), dict(shown=lambda title: bool(title))),
        ("pip-in", lambda: (driver.click_page(0.6, 0.5), driver.rest(1.5),
                            driver.command("action openarc::TogglePictureInPicture")), picture_in_picture("yes")),
        ("pip-out", lambda: driver.command("action openarc::TogglePictureInPicture"), picture_in_picture("no")),
        # Print shows the web view's dialog: GTK's print dialog on Linux, which leaves the shell running and closes
        # as its Cancel does; WebView2's print preview over the page (the step's picture), which Escape cancels.
        ("print", lambda: driver.command("action openarc::PrintPage"),
         print_dialog_shown if driver.name == "linux" else lambda state: []),
        ("print-cancelled",
         (lambda: driver.close_system_dialog("Print")) if driver.name == "linux" else lambda: driver.key("Escape"),
         lambda state: ["the print dialog still shows"] if driver.name == "linux" and driver.system_dialog("Print")
         else []),
        # The page's developer tools, which the shell docks beside the page.
        ("devtools", lambda: driver.command("action openarc::ShowDeveloperTools"), dict(devtools_docked=1)),
        ("devtools-closed", lambda: driver.command("action openarc::ShowDeveloperTools"), dict(devtools_docked=0)),
        # A secure site's certificate chain (needs the network).
        ("certificate-page", open_location("https://example.com/"),
         dict(url=lambda url: (url or "").startswith("https://example.com"))),
        ("certificates", lambda: None, lambda state: [] if re.fullmatch(r"[1-9][0-9]*", driver.command("certificates"))
         else ["no certificate"]),
        # The page's dialogs and context menu are the shell's.
        ("dialog-page", open_location(f"{site}/engine-dialog.html"), dict(shown="Dialogs")),
        ("dialog-confirm", lambda: driver.click_page(0.6, 0.5), dict(dialog=lambda title: bool(title))),
        ("dialog-prompt", lambda: driver.key("Return"), dict(dialog=lambda title: bool(title))),
        ("dialog-answered", lambda: driver.key("Return"), dict(dialog=None, shown="Confirmed parity")),
        ("page-menu", lambda: driver.right_click_page(0.6, 0.5),
         lambda state: [] if state.get("menu") and "Reload" in state["menu"] else [f"menu is {state.get('menu')!r}"]),
        ("page-menu-closed", lambda: driver.key("Escape"), dict(menu=None)),
        # A direct system launch has no Chrome process. Its stored choice takes effect after restart.
        ("switch-to-chromium", to_chromium, engines("chrome")),
        ("switch-back", lambda: driver.command("engine webkit"), engines("webkit")),
        ("webview-after-switch", open_location(f"{site}/engine-blocked.html"),
         dict(shown="Blocker ad blocked tracker blocked slot hidden")),
    ]


# How long a step's action may take before the window's state shows it was handled. The state the step found counts as
# its result only after this long: a step that expects nothing to change, or whose condition held before it.
QUIET = 0.8
# How long a step's condition gets to come true, and what is left of it for a step whose action failed.
LIMIT = 10.0
FAILED_LIMIT = 1.5


def play(driver: Driver, name: str, action: Callable[[], object], wanted) -> dict:
    """Plays one step: its action, then the window's state until it is what the step wants and stays so while the
    picture is taken. The report's row, with the seconds each part took."""
    started = time.monotonic()
    before = driver.state()
    failed = False
    try:
        action()
    except RuntimeError as error:
        failed = True
        driver.log(f"{name}: {error}")
    acted = time.monotonic()
    deadline = acted + (FAILED_LIMIT if failed else LIMIT)
    capturing = 0.

    def check(state: dict) -> list[str]:
        if not state:
            return ["the shell does not answer"]
        try:
            return wanted(state) if callable(wanted) else expect(state, **wanted)
        except RuntimeError as error:
            return [f"check failed: {error}"]

    def capture() -> list[str]:
        nonlocal capturing
        began = time.monotonic()
        try:
            driver.shot(name)
            return []
        except RuntimeError as error:
            return [f"capture failed: {error}"]
        finally:
            capturing += time.monotonic() - began

    while True:
        state = driver.state()
        late = time.monotonic() >= deadline
        if state == before and not late and time.monotonic() - acted < QUIET:
            time.sleep(POLL)
            continue
        problems = check(state)
        if problems and not late:
            time.sleep(POLL)
            continue
        missed = capture()
        if problems:
            break
        # What the step wants has to outlast the picture: a state on its way to another one does not count.
        latest = driver.state()
        if latest == state:
            break
        state, problems = latest, check(latest)
        if not problems or late:
            break
    problems = [*(["action failed"] if failed else []), *problems, *missed]
    ended = time.monotonic()
    return {"name": name, "ok": not problems, "problems": problems, "before": before, "state": state,
            "seconds": round(ended - started, 2),
            "phases": {"action": round(acted - started, 2), "wait": round(ended - acted - capturing, 2),
                       "capture": round(capturing, 2)}}


def timing(rows: list[dict]) -> str:
    seconds = [row["seconds"] for row in rows if "seconds" in row]
    if not seconds:
        return "no steps timed"
    return f"{sum(seconds) / 60:.1f} min in {len(seconds)} steps, median {statistics.median(seconds):.1f} s"


def slowest(report: Path, count: int) -> None:
    """Prints a report's slowest steps and where their time went."""
    rows = [row for row in json.loads((report / "results.json").read_text()) if "seconds" in row]
    print(timing(rows))
    for row in sorted(rows, key=lambda row: -row["seconds"])[:count]:
        parts = ", ".join(f"{part} {seconds:.1f}" for part, seconds in row["phases"].items())
        print(f"{row['seconds']:6.1f} s  {row['name']:32} {parts}")


class Choice(NamedTuple):
    """What of the scenario a run plays: all of it, or the named steps and the areas' with what each needs."""
    names: frozenset[str] = frozenset()
    areas: tuple[str, ...] = ()
    # Ladybird's steps play for a new Ladybird release or when asked for: by this, by their names or by their area.
    ladybird: bool = False
    # How many copies of the shell play side by side; none leaves it to the platform and the run's length.
    lanes: int | None = None


def choice(arguments: list[str]) -> Choice:
    """The command line's: step names, `--area=tabs,settings`, `--ladybird`, `--lanes=1`."""
    lanes = [int(argument.split("=", 1)[1]) for argument in arguments if argument.startswith("--lanes=")]
    areas = [argument.split("=", 1)[1] for argument in arguments if argument.startswith("--area=")]
    return Choice(frozenset(argument for argument in arguments if not argument.startswith("--")),
                  tuple(area for given in areas for area in given.split(",")), "--ladybird" in arguments,
                  lanes[-1] if lanes else None)


def show_slowest(report: Path, arguments: list[str]) -> bool:
    """`--slowest` or `--slowest=N` prints the last report's slowest steps in place of a run, `--help` the script's use."""
    if {"--help", "-h"} & set(arguments):
        print(sys.modules["__main__"].__doc__)
        return True
    asked = next((argument for argument in arguments if argument.split("=")[0] == "--slowest"), None)
    if asked:
        slowest(report, int(asked.partition("=")[2] or 25))
    return asked is not None


def is_ladybird(name: str) -> bool:
    return name.startswith("ladybird-")


def is_optional(name: str) -> bool:
    return is_ladybird(name) or name.startswith(journeys.POINTER_STEP)


def chosen(steps: list[Step], wanted: Choice, table: scenes.Scenes) -> tuple[set[str], list[str]]:
    """The names of the steps to play, and of the optional ones a full run leaves out."""
    if not wanted.names and not wanted.areas:
        left_out = [name for name, _, _ in steps if is_optional(name) and not (wanted.ladybird and is_ladybird(name))]
        return {name for name, _, _ in steps} - set(left_out), left_out
    scenes_of = scenes.scene_of([{"name": name} for name, _, _ in steps], table)
    scenario_steps = [{"name": name, "by_name": is_optional(name)
                       and table.get(scenes_of[name], ("", ()))[0] not in wanted.areas} for name, _, _ in steps]
    known = {name for name, _, _ in steps}
    played = scenes.select(scenario_steps, sorted(wanted.names & known), list(wanted.areas), True, table)
    return {step["name"] for step in played}, []


# A run of a few steps plays in one copy.
SHORT_RUN = 40
# How the problem of a step that was not played begins.
NOT_PLAYED = "not played: "


def step_seconds(report: Path) -> dict[str, float]:
    """How long each step took in the last run it played in."""
    try:
        return json.loads((report / "step-seconds.json").read_text())
    except (OSError, ValueError):
        return {}


def share_out(steps: list[str], count: int, seconds: dict[str, float], table: scenes.Scenes,
              together: set[str] = frozenset(), wanted: set[str] | None = None) -> list[list[str]]:
    """The steps each lane plays: whole scenes, the longest first to the lane with the least to play, which also plays
    what the scene needs. The scenes with a step of `together` go to the first lane. With `wanted`, only the scenes of
    these steps, whole: their last steps put back what the scenes after them count on."""
    scenario_steps = [{"name": name} for name in steps]
    scene_of = scenes.scene_of(scenario_steps, table)
    # A scene's last step brings the rest of it and what it needs.
    playing = {scene_of[name] for name in steps if wanted is None or name in wanted}
    last = {scene_of[name]: name for name in steps if scene_of[name] in playing}
    needed = {scene: scenes.before(name, scenario_steps, True, table) for scene, name in last.items()}

    def cost(names: set[str]) -> float:
        return sum(seconds.get(name, 1.5) for name in names)

    lanes: list[set[str]] = [set() for _ in range(count)]
    for scene in sorted(needed, key=lambda scene: (not together & needed[scene], -cost(needed[scene]))):
        lane = lanes[0] if together & needed[scene] else min(lanes, key=lambda lane: cost(lane | needed[scene]))
        lane |= needed[scene]
    # Each lane begins with the run's first step, the check that the window shows.
    return [[name for name in steps if name in lane or name == steps[0]] for lane in lanes if lane]


def play_round(driver: Driver, shared_out: list[list[str]], folder: Path, alone: bool = False) -> dict[str, dict]:
    """Plays each lane's steps side by side and brings their reports together: a row for each step. One that two lanes
    play, as scenes of both need it, passes when it passes in both."""
    shutil.rmtree(folder, ignore_errors=True)
    lanes: list[subprocess.Popen] = []
    try:
        for number, names in enumerate(shared_out, 1):
            (folder / str(number)).mkdir(parents=True)
            (folder / str(number) / "steps.json").write_text(json.dumps(names))
            lanes.append(subprocess.Popen(
                [sys.executable, str(Path(sys.argv[0]).resolve()), *sys.argv[1:]], stdin=subprocess.PIPE,
                env=dict(os.environ, OPENARC_CHECK_LANE=str(number), OPENARC_CHECK_RUN=driver.token,
                         OPENARC_CHECK_ALONE=str(int(alone)))))
        for lane in lanes:
            lane.wait()
    finally:
        # The end of its input stops a lane that still plays.
        for lane in lanes:
            with suppress(OSError):
                lane.stdin.close()
        for lane in lanes:
            with suppress(subprocess.TimeoutExpired):
                lane.wait(timeout=60)
    results: dict[str, dict] = {}
    for number, names in enumerate(shared_out, 1):
        report = folder / str(number)
        played = json.loads((report / "results.json").read_text()) if (report / "results.json").exists() else []
        found = {row["name"] for row in played}
        for row in played + [{"name": name, "ok": False, "problems": [f"{NOT_PLAYED}its lane stopped before it"],
                              "before": {}, "state": {}} for name in names if name not in found]:
            row["lane"] = number
            earlier = results.get(row["name"])
            if earlier is None or (earlier["ok"] and not row["ok"]):
                results[row["name"]] = row
        # The lane's pictures and traces join the run's; the one of a step both played is the one its row tells of.
        for file in [path for kind in ("png", "txt", "json") for path in report.glob(f"*.{kind}")]:
            if file.name not in ("results.json", "steps.json") and results.get(file.stem, {}).get("lane", number) == number:
                file.replace(driver.report / file.name)
    return results


# The most of a run that plays again after failures.
PLAYED_AGAIN = 0.4


def not_played(row: dict) -> bool:
    return any(problem.startswith(NOT_PLAYED) for problem in row["problems"])


def play_lanes(driver: Driver, steps: list[str], count: int, table: scenes.Scenes) -> list[dict]:
    """Plays the steps in lanes side by side, each this program again with a copy of its own. What a copy that died
    left over plays in fresh ones, but for the scenes that need the step it died at: one crash hides nothing else."""
    seconds = step_seconds(driver.report)
    results: dict[str, dict] = {}
    scenario_steps = [{"name": name} for name in steps]
    needed = {name: scenes.before(name, scenario_steps, True, table) for name in steps}
    scene_of = scenes.scene_of(scenario_steps, table)
    apart = {scene_of[name] for name in steps if driver.alone_steps & needed[name]}
    fatal: set[str] = set()
    for alone in (False, True):
        left = {name for name in steps if (scene_of[name] in apart) == alone}
        while left:
            shared_out = share_out(steps, 1 if alone else count, seconds, table, driver.one_lane_steps, left)
            driver.log(f"{sum(map(len, shared_out))} steps in {len(shared_out)} lanes" if len(shared_out) > 1 else
                       f"{len(shared_out[0])} steps in one copy")
            played = play_round(driver, shared_out, driver.report / "lanes", alone)
            for name, row in played.items():
                earlier = results.get(name)
                if earlier is None or not_played(earlier) or (earlier["ok"] and not row["ok"] and not not_played(row)):
                    results[name] = row
            fatal |= {name for name, row in played.items() if row.get("fatal")}
            before = left
            left = {name for name in left if (name not in results or not_played(results[name])) and not fatal & needed[name]}
            if left == before:
                break
    # A failed step's scene plays once more in one copy: beside the other lanes, or with others at work on the host, a
    # step can run out of its time. A run that failed all over has something else wrong with it.
    failed = {name for name, row in results.items() if not row["ok"] and not fatal & needed.get(name, set())}
    again = share_out(steps, 1, seconds, table, driver.one_lane_steps, failed) if failed else []
    if again and len(again[0]) <= len(steps) * PLAYED_AGAIN:
        driver.log(f"{len(failed)} steps failed: their scenes play again, {len(again[0])} steps in one copy")
        for name, row in play_round(driver, again, driver.report / "lanes", True).items():
            if name in failed and not not_played(row):
                results[name] = row | {"first_problems": results[name]["problems"]}
    order = {name: index for index, name in enumerate(steps)}
    return sorted(results.values(), key=lambda row: order.get(row["name"], len(order)))


# The fixture's temporary tabs that scenes look for by their titles. The others are for the scenes' addresses.
FIXTURE_TABS = ("Starter", "Orange", "Violet")


def leave_kept_tab(driver: Driver) -> None:
    """Shows a tab for the scenes' addresses before a scene when the one before left another open: an address the scene
    opens would replace that tab's page, which later scenes look for by its title. A tab with a real site's page (the
    release notes) closes: the site may still send it on, over the scene's address."""
    def left() -> bool:
        state = driver.state()
        if re.match(r"https?://(?!(127\.0\.0\.1|[\w.-]*localhost)[:/])", state.get("url") or ""):
            driver.command("action openarc::CloseTab")
            return False
        kept = {*(state.get("favorites") or []), *(state.get("pinned") or []), *FIXTURE_TABS}
        spare = [title for title in state.get("tabs") or [] if title not in kept]
        if state.get("shown") not in kept or not spare:
            return True
        # A page still loading may change its title before the press: the next look reads it anew.
        with suppress(RuntimeError):
            driver.command(f"press-tab {spare[-1]}")
        return False
    wait(left, 5)


def stop_with_the_run() -> None:
    """Ends this lane as Ctrl+C does, its copy stopped, once the run that started it is gone."""
    def watch() -> None:
        with suppress(OSError):
            while os.read(0, 1):
                pass
        os.kill(os.getpid(), signal.SIGINT)
    threading.Thread(target=watch, daemon=True).start()


def run(driver: Driver, names: set[str] | Choice, steps: Callable[[Driver], list[Step]] | None = None) -> None:
    """Plays the scenario's steps, or `steps`'s (the Mac plays the gestures alone, `mac_gestures.py`): all of them but
    the optional ones, or those `names` names, in the scenario with what they need."""
    wanted_steps = names if isinstance(names, Choice) else Choice(frozenset(names))
    names = set(wanted_steps.names)
    gone = ""
    switches = {"switch-to-chromium", "switch-back"}
    driver.switching_engines = (driver.engine == "webkit" or bool(switches & names) or any(map(is_ladybird, names))
                                or "ladybird" in wanted_steps.areas or (steps is None and not names))
    if steps is None and driver.name == "linux" and names == {"x11-tab-transfer"}:
        driver.switching_engines = True  # Use the fixture's local starter page on every engine.
        steps = lambda d: [d.x11_tab_transfer()]
    # A run stopped from outside, as by a time limit, takes its copies and its reservation with it.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    began = time.monotonic()
    results = []
    missing = names.copy()
    left_out: list[str] = []
    # The steps that begin a scene which needs none before it.
    openings: set[str] = set()
    if steps:
        playing = steps(driver)
        if names:
            playing = [step for step in playing if step[0] in names]
    else:
        web_view = driver.engine == "webkit"
        whole = (webview_scenario if web_view else scenario)(driver)
        table = desktop_scenes.WEB_VIEW if web_view else desktop_scenes.SCENARIO
        picked, left_out = chosen(whole, wanted_steps, table)
        if LANE:
            stop_with_the_run()
            left_out, missing = [], set()
            picked = set(json.loads((driver.report / "steps.json").read_text()))
        playing = [step for step in whole if step[0] in picked]
        openings = {name for name, _, _ in playing if name in table and not table[name][1]}
        count = wanted_steps.lanes or (driver.lanes if len(playing) > SHORT_RUN and not web_view else 1)
        if count > 1 and not LANE:
            driver.start_shared()
            try:
                results = play_lanes(driver, [name for name, _, _ in playing], count, table)
            finally:
                shutdown = driver.stop()
            missing -= {name for name, _, _ in playing}
            return report_run(driver, results, sorted(missing), left_out, shutdown, began)
    driver.start()
    ready = time.monotonic()
    try:
        for name, action, wanted in playing:
            missing.discard(name)
            if name in openings:
                leave_kept_tab(driver)
            row = play(driver, name, action, wanted)
            results.append(row)
            driver.log(f"{name:24} {row['seconds']:5.1f} s  "
                       f"{'ok' if row['ok'] else 'FAILED: ' + '; '.join(row['problems'])}")
            if not row["state"] and not driver.state():
                # Every later step would only wait for its answers.
                gone = name
                row["fatal"] = True
                break
        for name, problem in driver.collect().items():
            row = next((row for row in results if row["name"] == name), None)
            if row is None:
                row = {"name": name, "ok": True, "problems": [], "before": {}, "state": {}}
                results.append(row)
            row["ok"] = False
            row["problems"].append(f"capture failed: {problem}")
            driver.log(f"{name}: capture failed: {problem}")
    finally:
        shutdown = driver.stop()
    if gone:
        rest = [name for name, _, _ in playing[len(results):]]
        missing -= set(rest)
        problem = f"{NOT_PLAYED}the shell stopped answering at {gone}"
        driver.log(f"{len(rest)} steps {problem}")
        results += [{"name": name, "ok": False, "problems": [problem], "before": {}, "state": {}} for name in rest]
    report_run(driver, results, sorted(missing), left_out, shutdown, began, ready)


def report_run(driver: Driver, results: list[dict], unknown: list[str], left_out: list[str],
               shutdown: list[str] | None, began: float, ready: float | None = None) -> None:
    """Writes the report, says what failed and ends the program."""
    for name in unknown:
        driver.log(f"{name}: unknown step")
        results.append({"name": name, "ok": False, "problems": ["unknown step"], "before": {}, "state": {}})
    if shutdown:
        driver.log(f"shutdown failed: {'; '.join(shutdown)}")
        results.append({"name": "shutdown", "ok": False, "problems": shutdown, "before": {}, "state": {}})
    driver.report.mkdir(parents=True, exist_ok=True)
    (driver.report / "results.json").write_text(json.dumps(results, indent=1, ensure_ascii=False))
    if not LANE:
        seconds = step_seconds(driver.report) | {row["name"]: row["seconds"] for row in results if "seconds" in row}
        (driver.report / "step-seconds.json").write_text(json.dumps(seconds, indent=0, sort_keys=True))
    failed = [result["name"] for result in results if not result["ok"]]
    driver.log(f"{len(results) - len(failed)} of {len(results)} steps passed; report {driver.report}")
    if left_out:
        # Not in the results, where a row is a step that played.
        ladybird = sum(map(is_ladybird, left_out))
        driver.log(f"left out on purpose: {ladybird} Ladybird steps (--ladybird plays them), {len(left_out) - ladybird} "
                   f"journeys with the system's pointer (--area=person-journeys)")
    if again := [result["name"] for result in results if result["ok"] and result.get("first_problems")]:
        driver.log(f"passed only when played again in one copy: {', '.join(again)}")
    if failed and not LANE:
        driver.log(f"failed: {', '.join(failed)}")
    start = f", {ready - began:.0f} s to start" if ready else ""
    driver.log(f"{timing(results)}; {(time.monotonic() - began) / 60:.1f} min in all{start}")
    sys.exit(1 if failed else 0)
