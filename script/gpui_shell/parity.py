#!/usr/bin/env python3
"""The GPUI shell's scenario on the Mac (docs/gpui-parity.md).

Plays one scenario on an isolated copy of a built OpenArc.app, on a profile fixture, at one window size and
appearance, through accessibility, background keys and the shell's control file; checks each step's state; and
writes, per step, the window's picture and, per transition, its recording frame by frame. A step's picture and facts
are compared with those of the run last accepted as the reference (`run --accept`), kept beside the copy.

  script/gpui_shell/parity.py prepare APP     make the copy, its peer for the sync steps, and the profile fixture
  script/gpui_shell/parity.py run             play the scenario in several lanes at once and write the report
  script/gpui_shell/parity.py run STEP...     only these steps, after the ones they need (scenes.py)
  script/gpui_shell/parity.py run --area A,B  only these areas' steps
  script/gpui_shell/parity.py run --accept    keep this run's pictures and facts as the reference
  script/gpui_shell/parity.py slowest [N]     the last report's slowest steps and where their time went
  script/gpui_shell/parity.py stop            stop the copies

Everything runs in the background: the copy starts with --no-activate through LaunchServices, input goes to its
process, captures read its windows. Steps that need the real pointer (hover, press, drag) are marked and run only
with --pointer, which moves it: only while nobody uses the Mac.
"""

from __future__ import annotations

import argparse
import calendar
import contextlib
import fcntl
import functools
import hashlib
import html
import http.server
import json
import math
import os
import plistlib
import re
import select
import shutil
import signal
import sqlite3
import statistics
import subprocess
import sys
import threading
import time
import types
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

import journeys
import scenes
from PIL import Image, ImageChops, ImageDraw, ImageOps, ImageStat

# In script/, which `journeys` puts on the path.
import own_display

ROOT = Path(__file__).resolve().parents[2]
HERE = ROOT / "script" / "gpui_shell" / "parity"
WORK = Path(os.environ.get("OPENARC_PARITY_WORK") or Path.home() / "Library" / "Caches" / "OpenArcParity")
# A run plays in lanes, each a process of its own with its own copy, display, profile, ports and sockets, so several
# play side by side (`play_lanes`). Lane 0 is the copy `prepare` makes, which the lanes' copies are cloned from.
LANE = int(os.environ.get("OPENARC_PARITY_LANE") or 0)
LANE_TAG = f"-{LANE}" if LANE else ""
LANE_PORTS = 47800 + 10 * LANE if LANE else 47740
BIN = WORK / "bin"
FIXTURE = WORK / "fixture"
SUPPORT = Path.home() / "Library" / "Application Support" / "OpenArc"
LIBRARY = "libopenarc_desktop.dylib"
PORT = 47731
HOST = "openarc-parity.localhost"
# The engine both copies run: the Chrome engine, or `OPENARC_PARITY_ENGINE` (webkit, ladybird) for a run of its own.
ENGINE = os.environ.get("OPENARC_PARITY_ENGINE", "chrome")
SEED_SUFFIX = "parity-seed"
SEED_SOCKET = "/tmp/oa-parity-seed.sock"
WINDOW_FRAME = (80, 60, 1280, 820)


def log(message: str) -> None:
    # In one write: the lanes print to one place.
    sys.stdout.write(f"[parity{LANE_TAG}] {message}\n")
    sys.stdout.flush()


def lane_dir() -> Path:
    """The lane's own files: its copies, logs, control files and downloads."""
    return WORK / "lanes" / str(LANE) if LANE else WORK


def import_home_dir() -> Path:
    """A home with another browser's files for the import steps (`import_home`)."""
    return lane_dir() / "import-home"


# Where a step's time goes, by phase, in seconds: `phase` counts what runs inside it, less the phases inside that.
PHASES: dict[str, float] = {}
_PHASE_STACK: list[float] = []


@contextlib.contextmanager
def phase(name: str):
    start = time.monotonic()
    _PHASE_STACK.append(0.0)
    try:
        yield
    finally:
        spent = time.monotonic() - start
        inside = _PHASE_STACK.pop()
        PHASES[name] = PHASES.get(name, 0.0) + spent - inside
        if _PHASE_STACK:
            _PHASE_STACK[-1] += spent


def timed(name: str):
    """A function whose time counts as the phase `name`."""
    def wrap(function):
        @functools.wraps(function)
        def call(*arguments, **options):
            with phase(name):
                return function(*arguments, **options)
        return call
    return wrap


def pause(seconds: float) -> None:
    with phase("wait"):
        time.sleep(seconds)


# Whether steps may bring a copy to the front, move the real pointer or show a menu over the screen. Off unless
# OPENARC_PARITY_ALLOW_FRONT=1: someone may be working at the Mac, and any of these takes their focus.
FRONT_ALLOWED = os.environ.get("OPENARC_PARITY_ALLOW_FRONT") == "1"
# OPENARC_PARITY_FRONT_CURVES=1 beside it: a step that records motion brings each copy to the front in turn.
FRONT_CURVES = FRONT_ALLOWED and os.environ.get("OPENARC_PARITY_FRONT_CURVES") == "1"
# The run's own display while a run plays (`RunDisplay`).
DISPLAY: list = [None]
# Whether the run may move the real pointer (`--pointer`), for steps that run without it in part.
POINTER_RUN: list = [False]
# What brings a window to the front or moves the pointer in a script the run gives Swift.
FRONT_MARKERS = ("activate(options", "cghidEventTap", ".post(tap:")
# cua-driver's tools that click or move the pointer (a menu they open shows over the screen and takes the keys).
FRONT_CUA_TOOLS = {"click", "right_click", "double_click", "drag", "move_cursor", "bring_to_front", "type_text",
                   "press_key", "hotkey", "scroll"}


class FrontRefused(RuntimeError):
    """A step would have brought a copy to the front or moved the pointer while that is not allowed."""


def refuse_front(command: list[str]) -> None:
    if FRONT_ALLOWED:
        return
    script = " ".join(command[2:]) if command[:2] == ["/usr/bin/swift", "-e"] else ""
    if any(marker in script for marker in FRONT_MARKERS):
        raise FrontRefused("brings a copy to the front or moves the pointer (OPENARC_PARITY_ALLOW_FRONT=1)")
    # cua-driver's click goes to the window's process without the pointer; on the run's own display it shows nothing.
    # So does its scroll at a point of a window.
    # So does its drag posted to a window in the background, which holds a press without the pointer (`press_hold`).
    background_click = DISPLAY[0] is not None and len(command) > 2 and (
        command[2] in ("click", "scroll")
        or (command[2] == "drag" and len(command) > 3 and '"delivery_mode": "background"' in command[3]))
    if command[:2] == ["cua-driver", "call"] and len(command) > 2 and command[2] in FRONT_CUA_TOOLS \
            and not background_click:
        raise FrontRefused(f"cua-driver {command[2]} (OPENARC_PARITY_ALLOW_FRONT=1)")
    # The helper's commands that raise windows over other apps', show a menu over the screen or post through the
    # system's event stream to whatever lies under the pointer.
    if command and command[0] == str(BIN / "ax") and len(command) > 1 and (
            command[1] in ("raiseall", "pinch", "showmenu") or (command[1] == "swipe" and command[-1] == "hid")):
        raise FrontRefused(f"ax {command[1]} (OPENARC_PARITY_ALLOW_FRONT=1)")


def system_prompt_frames() -> list[tuple[str, float, float, float, float]]:
    """The system's prompts on screen (`ax prompts`): owner and frame in screen points, top-left origin."""
    if not (BIN / "ax").exists():
        return []
    listed = subprocess.run([str(BIN / "ax"), "prompts", "0"], capture_output=True, text=True, timeout=30).stdout
    frames = []
    for line in listed.splitlines():
        parts = line.split()
        if len(parts) == 5:
            frames.append((parts[0], *(float(value) for value in parts[1:])))
    return frames


def refuse_prompt_press(command: list[str]) -> None:
    """Real pointer input whose points fall on a system prompt (a privacy or keychain prompt over the run's display)
    is not sent: the prompt's buttons are the person's. The press points are read from the input's script."""
    points: list[tuple[float, float]] = []
    if command[:2] == ["/usr/bin/swift", "-e"] and "MouseDown" in command[2]:
        script = command[2]
        number = r"(-?\d+(?:\.\d+)?)"
        points += [(float(x), float(y)) for x, y in re.findall(rf"CGPoint\(x: {number}, y: {number}\)", script)]
        points += [(float(x), float(y)) for x, y in re.findall(rf"post\(\.\w+, {number}, {number}\)", script)]
    elif command and command[0] == str(BIN / "dragsource"):
        values = [float(value) for value in command[2:] if re.fullmatch(r"-?\d+(\.\d+)?", value)]
        points += list(zip(values[0::2], values[1::2]))
    if not points:
        return
    for owner, x, y, width, height in system_prompt_frames():
        for px, py in points:
            if x - 12 <= px <= x + width + 12 and y - 12 <= py <= y + height + 12:
                raise FrontRefused(f"the real pointer would press on a system prompt ({owner} at {int(x)}, {int(y)})")


def run(command: list[str], check: bool = True, timeout: float = 120, env: dict | None = None):
    refuse_front(command)
    refuse_prompt_press(command)
    if command[:3] == ["/usr/sbin/screencapture", "-x", "-o"] and Stillness.shot(command[3][2:], command[4]):
        return subprocess.CompletedProcess(command, 0, "", "")
    with phase("capture" if command[0] == "/usr/sbin/screencapture" else "helper"):
        result = subprocess.run(command, capture_output=True, text=True, timeout=timeout, env=env)
    # The run's own input, background steps' included, resets the Mac's idle time: it is not the person's.
    if command and (command[0] in ("cua-driver", "/usr/bin/swift") or command[0].startswith((str(BIN), str(lane_dir() / "bin")))):
        note_own_input()
    if check and result.returncode != 0:
        raise RuntimeError(f"{command[0]}: {(result.stderr or result.stdout).strip()[:500]}")
    return result


def wait_until(predicate, timeout: float, interval: float = 0.25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        pause(interval)
    return None


# MARK: - Copies


class Copy:
    """The run's isolated copy of the app (`gpui`), or its `peer`: a second copy with a profile of its own, for the
    steps that take two clients of one account (sync)."""

    def __init__(self, kind: str):
        self.kind = kind
        # Every copy draws with the GPUI shell; the steps' branches for another interface no longer run.
        self.gpui = True
        self.app = lane_dir() / ("OpenArcParityGPUI.app" if kind == "gpui" else "OpenArcParityPeer.app")
        self.bundle_id = f"com.levochkaa.OpenArc.parity-{kind}{LANE_TAG}"
        self.name = "OpenArc Parity GPUI" if kind == "gpui" else "OpenArc Parity Peer"
        self.suffix = f"parity-{kind}{LANE_TAG}"
        # The runtime suffix the copy last started with, which names its pasteboard.
        self.launched_suffix = self.suffix
        self.pid: int | None = None
        self.window: int | None = None
        self.peek_windows: dict[str, int] = {}
        self.peek_label_width: int | None = None
        self.peek_scales: tuple[float, float] | None = None
        self.peek_page_heights: dict[str, int] = {}

    def make(self, source: Path, bundled: bool = False) -> None:
        self.stop()
        shutil.rmtree(self.app, ignore_errors=True)
        run(["/bin/cp", "-cR", str(source), str(self.app)], timeout=300)
        contents = self.app / "Contents"
        (contents / "embedded.provisionprofile").unlink(missing_ok=True)
        original = plistlib.loads((source / "Contents" / "Info.plist").read_bytes())["CFBundleIdentifier"]
        set_identity(contents / "Info.plist", self.bundle_id, self.name)
        frameworks = contents / "Frameworks"
        engine = frameworks / "OpenArc Framework.framework"
        helpers = sorted(frameworks.glob("*Helper*.app"))
        engine_helpers = sorted(engine.glob("Versions/Current/Helpers/*.app"))
        for helper in [*helpers, *engine_helpers]:
            plist = helper / "Contents" / "Info.plist"
            helper_id = plistlib.loads(plist.read_bytes()).get("CFBundleIdentifier", "")
            if helper_id.startswith(original):
                set_identity(plist, self.bundle_id + helper_id[len(original):], None)
        if self.gpui and not bundled:
            shutil.copy2(shell_library(), frameworks / LIBRARY)
            run(["/usr/bin/install_name_tool", "-id", f"@rpath/{LIBRARY}", str(frameworks / LIBRARY)])
        entitlements = lane_dir() / "entitlements.plist"
        entitlements.write_bytes(plistlib.dumps({"com.apple.security.get-task-allow": True}))
        identity = signing_identity()
        # The Chrome engine's framework seals its helpers: helpers first, then the framework, then the app.
        bundles = [*engine_helpers, engine] if engine_helpers else []
        bundles += helpers
        if self.gpui:
            bundles.append(frameworks / LIBRARY)
        for bundle in [*bundles, self.app]:
            run(["/usr/bin/codesign", "--force", "--sign", identity, "--entitlements", str(entitlements),
                 "--timestamp=none", str(bundle)], timeout=300)
        self.reset_defaults()

    def clone(self, source: Path) -> None:
        """Makes the lane's copy of a prepared one. Only the app itself gets the lane's identity: its helpers and
        frameworks keep their seals, so the clone shares their files on disk."""
        self.stop()
        shutil.rmtree(self.app, ignore_errors=True)
        run(["/bin/cp", "-cR", str(source), str(self.app)], timeout=300)
        set_identity(self.app / "Contents" / "Info.plist", self.bundle_id, self.name)
        run(["/usr/bin/codesign", "--force", "--sign", signing_identity(), "--timestamp=none",
             "--preserve-metadata=entitlements,flags,runtime", str(self.app)], timeout=300)
        self.reset_defaults()

    def refresh_library(self) -> None:
        """Builds the shell and puts the library into the GPUI copy, so a run shows the current code.
        OPENARC_PARITY_SHELL_BUILT=1 takes the library `gpui_shell.sh build` made last instead, so a run started after
        a build holds the build host only for that build."""
        if os.environ.get("OPENARC_PARITY_SHELL_BUILT") != "1":
            subprocess.run([str(ROOT / "script" / "gpui_shell.sh"), "build"], check=True)
        frameworks = self.app / "Contents" / "Frameworks"
        library = shell_library()
        shutil.copy2(library, frameworks / LIBRARY)
        run(["/usr/bin/install_name_tool", "-id", f"@rpath/{LIBRARY}", str(frameworks / LIBRARY)])
        identity = signing_identity()
        run(["/usr/bin/codesign", "--force", "--sign", identity, "--timestamp=none", str(frameworks / LIBRARY)])
        run(["/usr/bin/codesign", "--force", "--sign", identity, "--timestamp=none",
             "--preserve-metadata=identifier,entitlements,requirements,flags,runtime", str(self.app)])

    def downloads(self) -> Path:
        """The copy's own download folder: both copies download the same files, which in one folder would be
        renamed."""
        return lane_dir() / "downloads" / self.kind

    def reset_defaults(self) -> None:
        run(["/usr/bin/defaults", "delete", self.bundle_id], check=False)
        self.downloads().mkdir(parents=True, exist_ok=True)
        # What the run downloads goes again, so the next run downloads it under the same name.
        for path in self.downloads().iterdir():
            if path.name not in ("wide-orange.jpg", "tall-blue.png"):
                path.unlink()
        for key, kind, value in [
            ("browser.settings.onboardingCompleted", "-bool", "YES"),
            ("browser.settings.agentAccessEnabled", "-bool", "YES"),
            # No consent prompt for the run's own `openarc` calls.
            ("browser.settings.agentAutoApprove", "-bool", "YES"),
            ("SUEnableAutomaticChecks", "-bool", "NO"),
            ("SUAutomaticallyUpdate", "-bool", "NO"),
            ("ApplePersistenceIgnoreState", "-bool", "YES"),
            ("NSAppSleepDisabled", "-bool", "YES"),
            # A blurred background shows whatever lies behind the window; the solid one compares alike.
            ("browser.settings.blurredChromeBackgroundEnabled", "-bool", "NO"),
            # Downloads stay in the run's own folder: ~/Downloads would ask the person for access to it.
            ("browser.settings.downloadDirectoryPath", "-string", str(self.downloads())),
            ("browser.settings.boosts", "-data", json.dumps(SEEDED_BOOSTS, separators=(",", ":")).encode().hex()),
            # Adaptive Dark Mode starts off, as the site control center's step turns it on.
            ("browser.adaptiveDarkMode.enabled", "-bool", "NO"),
        ]:
            run(["/usr/bin/defaults", "write", self.bundle_id, key, kind, value])
        # Media leaves out Documents, Desktop and screenshots, whose reading would ask the person for access; it
        # lists the run's downloads folder and the captures, where two pictures wait.
        run(["/usr/bin/defaults", "write", self.bundle_id, "browser.settings.hiddenMediaSources", "-array",
             "documents", "desktop", "screenshots"])
        media_pictures(self.downloads())

    def restore_profile(self) -> None:
        # The account session (`account_folder`) goes with the profile: the copy starts signed out.
        for name in (f"CEF-{self.suffix}", f"Session-{self.suffix}", f"Account-{self.suffix}"):
            shutil.rmtree(SUPPORT / name, ignore_errors=True)
        if (FIXTURE / "Session").exists():
            shutil.copytree(FIXTURE / "Session", SUPPORT / f"Session-{self.suffix}")

    def debugging_port(self) -> int:
        return LANE_PORTS + (1 if self.kind == "gpui" else 0)

    def launch(self, suffix: str | None = None, extra: list[str] | None = None, env: dict | None = None,
               urls: tuple = ()) -> int:
        # The audio steps' page plays without a click first.
        # `--parity-background`: the copy never activates itself and its panels never take the person's typing.
        self.launched_suffix = suffix or self.suffix
        arguments = [f"--runtime-suffix={self.launched_suffix}", "--no-activate", "--parity-background",
                     "--use-mock-keychain",
                     f"--openarc-engine={ENGINE}", "--autoplay-policy=no-user-gesture-required",
                     # Page input with modifier keys, in the background (`parity/cdp.mjs`).
                     f"--remote-debugging-port={self.debugging_port()}", *(extra or [])]
        # A socket of the copy's own: the default one is the person's OpenArc's.
        if not any(argument.startswith("--agent-socket=") for argument in arguments):
            arguments.append(f"--agent-socket={self.agent_socket()}")
        log_path = lane_dir() / f"{self.kind}.log"
        # LaunchServices with -g keeps the copy in the background; started from a shell it would come to the front.
        # Another browser's data comes from the run's fixture home (`import_home`), never the person's browsers.
        environment = ["--env", f"OPENARC_IMPORT_HOME={import_home_dir()}"]
        # The account session in a file of the run's (`BrowserAuthSessionStore`), never the person's keychain.
        environment += ["--env", f"OPENARC_PARITY_ACCOUNT_DIR={self.account_folder()}"]
        # Settings ▸ Passwords' Copy and Edit take Touch ID as given (Debug builds with a runtime suffix only), so no
        # prompt comes up on the person's screen; the GPUI copy keeps what it copies off the person's clipboard.
        environment += ["--env", "OPENARC_PARITY_AUTHENTICATION=allow", "--env", "OPENARC_PARITY_CLIPBOARD=off"]
        # Its windows come on screen on the run's own display, never first on the person's (`BrowserMain.mm`).
        if DISPLAY[0] is not None:
            environment += ["--env", f"OPENARC_PARITY_DISPLAY={DISPLAY[0].display_id}"]
            # The video window opens a window's width and 40 pt left of where the engine puts it, the GPUI copy's two:
            # neither covers the other, and none moves once it shows.
            environment += ["--env", f"OPENARC_PARITY_FLOATING_SLOT={2 if self.kind == "gpui" else 1}"]
        if FRONT_ALLOWED:
            # The steps that bring the copy forward keep it there (`BrowserMain.mm`).
            environment += ["--env", "OPENARC_PARITY_ALLOW_FRONT=1"]
        # A download opened in the app the system has for it is written to a file of the run's instead
        # (`BrowserDownloadOpening.openWithSystem`, `ui::downloads::open_with_system`): nothing mounts or unpacks.
        environment += ["--env", f"OPENARC_SYSTEM_OPEN_LOG={self.system_open_log()}"]
        for key, value in (env or {}).items():
            environment += ["--env", f"{key}={value}"]
        if self.gpui:
            # The shell's control file (`ui/window/control.rs`) takes actions a background app's menus do not.
            self.control_path().write_text("")
            environment += ["--env", f"OPENARC_SHELL_CONTROL={self.control_path()}"]
            # OPENARC_SHELL_LOG=debug for the run logs the shell's input and page events too.
            if os.environ.get("OPENARC_SHELL_LOG"):
                environment += ["--env", f"OPENARC_SHELL_LOG={os.environ['OPENARC_SHELL_LOG']}"]
        start_app(self.app, arguments, environment, log_path, urls)
        executable = str(self.app / "Contents" / "MacOS" / "OpenArc")

        def main_pid():
            output = run(["/usr/bin/pgrep", "-f", f"^{executable}( |$)"], check=False).stdout.split()
            return int(output[0]) if output else None

        self.pid = wait_until(main_pid, 20, 0.2)
        if not self.pid:
            raise RuntimeError(f"the {self.kind} copy did not start; see {log_path}")
        return self.pid

    def account_folder(self) -> Path:
        """Where the copy keeps its account session (`OPENARC_PARITY_ACCOUNT_DIR`)."""
        return SUPPORT / f"Account-{self.launched_suffix}"

    def pasteboard(self) -> str:
        """The pasteboard the copy copies to and pastes from in place of the person's clipboard (`BrowserMain.mm`)."""
        return f"com.levochkaa.OpenArc.parity.{self.launched_suffix}"

    def pasteboard_text(self) -> str:
        return run([str(BIN / "pasteboard"), "read", self.pasteboard()], check=False).stdout

    def agent_socket(self) -> str:
        """The copy's agent socket, short enough for a Unix socket's address."""
        return f"/tmp/oa-parity-{self.kind}{LANE_TAG}.sock"

    def control_path(self) -> Path:
        return lane_dir() / f"{self.kind}.control"

    def system_open_log(self) -> Path:
        """The files the copy asked the system to open, a line each (`OPENARC_SYSTEM_OPEN_LOG`)."""
        return lane_dir() / f"{self.kind}.system-open.log"

    def control(self, line: str, timeout: float = 10) -> str:
        """Sends the GPUI shell one control command and waits for its answer."""
        path = self.control_path()
        sent = len(path.read_text().splitlines()) + 1
        with path.open("a") as file:
            file.write(line + "\n")
        answers = path.with_suffix(".out")
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            for answer in (answers.read_text().splitlines() if answers.exists() else []):
                head, _, rest = answer.partition(" ")
                if head == str(sent):
                    return rest
            pause(0.1)
        return "error: no answer"

    def find_window(self) -> int:
        def window():
            windows = cua("list_windows", {"pid": self.pid}).get("windows", [])
            # Not the Chrome engine's hidden host window, which may count as on screen.
            windows = [w for w in windows if w.get("layer") == 0 and w.get("is_on_screen")
                       and w["bounds"]["width"] > 400 and w.get("title") != "OpenArc Engine Host"]
            biggest = max(windows, key=lambda w: w["bounds"]["width"] * w["bounds"]["height"], default=None)
            return biggest["window_id"] if biggest else None

        self.window = wait_until(window, 40, 0.5)
        if not self.window:
            raise RuntimeError(f"the {self.kind} copy showed no window")
        return self.window

    def bounds(self) -> tuple:
        for window in cua("list_windows", {"pid": self.pid}).get("windows", []):
            if window["window_id"] == self.window:
                b = window["bounds"]
                return (round(b["x"]), round(b["y"]), round(b["width"]), round(b["height"]))
        return ()

    def place(self) -> None:
        """Puts the window at WINDOW_FRAME. AppKit restores its saved frame a moment after launch, so this checks
        and tries again until the frame holds."""
        for _ in range(10):
            x, y, width, height = WINDOW_FRAME
            if self.bounds() == WINDOW_FRAME:
                return
            cua("set_window_frame", {"pid": self.pid, "window_id": self.window, "x": x, "y": y, "width": width,
                                     "height": height})
            pause(0.5)
        raise RuntimeError(f"the {self.kind} window stays at {self.bounds()}, not {WINDOW_FRAME}")

    def popup(self) -> dict | None:
        """The copy's popover or panel on screen beside its main window, the largest one: its id and frame."""
        windows = [w for w in cua("list_windows", {"pid": self.pid}).get("windows", [])
                   if w["window_id"] != self.window and w.get("is_on_screen") and w.get("title") != "OpenArc Engine Host"
                   and 120 < w["bounds"]["width"] < 900 and 120 < w["bounds"]["height"] < 1100]
        return max(windows, key=lambda w: w["bounds"]["width"] * w["bounds"]["height"], default=None)

    def stop(self) -> None:
        # SIGTERM would show the quit alert; helpers outlive the main process for a moment.
        run(["/usr/bin/pkill", "-9", "-f", str(self.app) + "/"], check=False)
        wait_until(lambda: not run(["/usr/bin/pgrep", "-f", str(self.app) + "/"], check=False).stdout.strip(), 10, 0.3)
        self.pid = None

    # Input and reading

    def keys(self, keys: list[str], post: bool = False) -> float:
        """Posts the combo to the process (the AppKit command bar is a window of its own that takes the keys);
        returns when, in ms of CLOCK_UPTIME_RAW, as the frame recorder counts. A combo a menu item has presses the
        item, unless `post` sends the keys anyway, for a view that takes them before the menus."""
        moment = float(run([str(BIN / "ax"), "post" if post else "key", str(self.pid), "+".join(keys)]).stdout.split()[0])
        note_own_input()
        return moment

    def type(self, text: str) -> float:
        moment = float(run([str(BIN / "ax"), "type", str(self.pid), text]).stdout.split()[0])
        note_own_input()
        return moment

    def elements(self, prefix: str) -> list[dict]:
        output = run([str(BIN / "ax"), "list", str(self.pid), prefix], check=False).stdout
        return [json.loads(line) for line in output.splitlines() if line.strip()]

    def press(self, identifier: str) -> bool:
        pressed = run([str(BIN / "ax"), "press", str(self.pid), identifier], check=False).returncode == 0
        note_own_input()
        return pressed

    def timed_press(self, identifier: str) -> float:
        """Time the AXPress itself, excluding both the row lookup and the helper's walk to the identifier."""
        before = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        answer = run([str(BIN / "ax"), "press", str(self.pid), identifier, "--timed"])
        after = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        try:
            moment = float(answer.stdout)
        except ValueError as error:
            raise RuntimeError(f"missing AXPress timestamp: {answer.stdout!r}") from error
        if not before <= moment <= after:
            raise RuntimeError(f"AXPress outside the uptime interval {before}…{after}: {moment}")
        return moment

    def capture(self, path: Path) -> Path:
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{self.window}", str(path)])
        return path


def start_app(app: Path, arguments: list[str], environment: list[str], log_path: Path, urls: tuple = ()) -> None:
    """Starts the copy through LaunchServices in the background (`open -g`; started from a shell it would come to the
    front), with `environment`'s `--env NAME=VALUE` pairs. It shows in the Dock until it checks in, then turns into an
    accessory app (`--parity-background`). `urls` go to it as it starts, as a link another app opens starts it."""
    run(["/usr/bin/open", "-g", "-n", "-a", str(app), *environment, "--stdout", str(log_path), "--stderr",
         str(log_path), *urls, "--args", *arguments])


def set_identity(plist: Path, bundle_id: str, name: str | None) -> None:
    run(["/usr/bin/plutil", "-replace", "CFBundleIdentifier", "-string", bundle_id, str(plist)])
    if name:
        run(["/usr/bin/plutil", "-replace", "CFBundleDisplayName", "-string", name, str(plist)])


@functools.cache
def shell_library() -> Path:
    """The library `gpui_shell.sh build` made last: on the build host, or here."""
    output = subprocess.run([str(ROOT / "script" / "gpui_shell.sh"), "library"], check=True, capture_output=True,
                            text=True).stdout
    return Path(output.strip())


def signing_identity() -> str:
    output = run(["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"], check=False).stdout
    for line in output.splitlines():
        if '"Apple Development:' in line:
            return line.split('"')[1]
    return "-"


# The cua-driver session's label: a new one each run, and again whenever cua-driver ended the last one.
_CUA_SESSION = [0]
# Sessions whose agent cursor is off: a pointer with the session's name, it floats over the screen and would show in
# the captures taken from it.
_CURSOR_OFF: set[str] = set()


def cua(tool: str, arguments: dict) -> dict:
    # A label per run: cua-driver ends an idle session, and an ended label stays refused, so the next one is taken.
    for _ in range(4):
        # A slide of the screens (`Beacon` in still.swift) makes what it reads or presses wrong a moment later.
        Stillness.home()
        payload = dict(arguments, session=f"openarc-parity-{os.getpid()}-{_CUA_SESSION[0]}")
        result = run(["cua-driver", "call", tool, json.dumps(payload)], check=False)
        said = result.stderr + result.stdout
        if result.returncode == 0:
            break
        if "px_frame_mismatch" in said:
            # The window changed its place as cua-driver looked: it sent nothing yet.
            pause(0.3)
            continue
        if "session has ended" in said:
            _CUA_SESSION[0] += 1
        elif tool == "get_window_state" and "No content produced" in said:
            # One driver serves every lane, and a look at a window can come back empty while it takes another's.
            pause(0.5)
        else:
            break
    if result.returncode == 0 and payload["session"] not in _CURSOR_OFF:
        _CURSOR_OFF.add(payload["session"])
        run(["cua-driver", "call", "set_agent_cursor_enabled",
             json.dumps({"session": payload["session"], "enabled": False})], check=False)
    text = result.stdout.strip()
    try:
        data = json.loads(text) if text else {}
    except json.JSONDecodeError:
        data = {"raw": text}
    if result.returncode != 0:
        raise RuntimeError(f"cua-driver {tool}: {(result.stderr or text).strip()[:400]}")
    return data


# Two Boosts of one site the steps open (`boost-two`), in both copies from the start: the first turns the page's
# colors around and tints them, which the engine paints itself so pictures keep theirs; the second squares the box.
# The site is a subdomain of the fixture's, so its other pages stay as they are.
SEEDED_BOOSTS = [
    {"syncID": "PARITY-BOOST-NIGHT", "host": "boosts.openarc-parity.localhost", "isEnabled": True, "css": "",
     "javaScript": "", "zappedSelectors": [], "title": "Night",
     "colors": {"tint": {"hue": 200, "saturation": 0.6, "secondaryHueOffset": 30}, "invertsLightness": True,
                "contrast": 1, "brightness": 1, "originalSaturation": 0.2}},
    {"syncID": "PARITY-BOOST-SQUARE", "host": "boosts.openarc-parity.localhost", "isEnabled": True,
     "css": ".promo { border-radius: 0 !important; }", "javaScript": "", "zappedSelectors": [], "title": "Square"},
]


# MARK: - Fixture pages


def media_pictures(folder: Path) -> None:
    """Two pictures for Media in a copy's downloads folder, a wide JPEG and a tall PNG, the PNG newer."""
    folder.mkdir(parents=True, exist_ok=True)
    for name, size, color, age in (("wide-orange.jpg", "640x360", "#dc7828", 60), ("tall-blue.png", "300x500", "#3c96dc", 30)):
        path = folder / name
        if not path.exists():
            # sips makes a picture from nothing but a size and a color, with what macOS ships.
            run(["/usr/bin/sips", "-s", "format", "jpeg" if name.endswith(".jpg") else "png", "-z",
                 size.split("x")[1], size.split("x")[0], "--padColor", color.lstrip("#"),
                 "/System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericDocumentIcon.icns",
                 "--out", str(path)], check=False)
        moment = time.time() - age
        os.utime(path, (moment, moment))


class Pages:
    """Serves script/gpui_shell/parity/pages on a fixed loopback port, so the fixture's addresses stay valid. A
    run serves them for all its lanes; the share-frames step's lane serves its own, whose requests it reads."""

    def __init__(self, serve: bool = True):
        self.server = None
        if not serve:
            return
        handler = functools.partial(Quiet, directory=str(HERE / "pages"))
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), handler)
        self.server.frame_events = []
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @staticmethod
    def url(name: str) -> str:
        # Chromium resolves *.localhost to the loopback; localhost and 127.0.0.1 themselves would put the pages in
        # Developer Mode (a host under each row's title, the developer toolbar).
        return f"http://{HOST}:{PORT}/{name}"

    def close(self) -> None:
        if self.server:
            self.server.shutdown()
            self.server.server_close()


ACCOUNT_PORT = LANE_PORTS + (9 if LANE else 10)
ACCOUNT_EMAIL = "parity@openarc.test"
ACCOUNT_CODE = "123456"


class AccountServer:
    """A loopback stand-in for the sync server's account API, for the Accounts steps: email is its only sign-in
    method, the code is always ACCOUNT_CODE, the account shares nothing, and sync answers 503, so a copy that syncs
    goes on showing its own state. No request leaves the Mac."""

    def __init__(self):
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", ACCOUNT_PORT), AccountHandler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @staticmethod
    def url() -> str:
        return f"http://127.0.0.1:{ACCOUNT_PORT}"

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()


class AccountHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_arguments) -> None:
        pass

    def answer(self, status: int, body: dict | None = None) -> None:
        data = json.dumps(body).encode() if body is not None else b""
        self.send_response(status)
        if body is not None:
            self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self) -> dict:
        length = int(self.headers.get("Content-Length") or 0)
        try:
            return json.loads(self.rfile.read(length) or b"{}")
        except ValueError:
            return {}

    def do_GET(self) -> None:
        if self.path.startswith("/v1/auth/providers"):
            self.answer(200, {"providers": ["email"]})
        elif self.path.startswith("/v1/shares"):
            self.answer(200, {"shares": []})
        else:
            self.answer(404, {"message": "Not found"})

    def do_POST(self) -> None:
        body = self.body()
        if self.path.startswith("/v1/auth/email/start"):
            self.answer(202, {"expiresIn": 600, "resendIn": 60})
        elif self.path.startswith("/v1/auth/email/verify"):
            if body.get("code") != ACCOUNT_CODE:
                self.answer(401, {"message": "Invalid code"})
                return
            self.answer(201, {
                "accessToken": "parity-token", "tokenType": "Bearer", "expiresIn": 3600,
                "user": {"id": "parity-user", "email": body.get("email")},
                "device": {"id": "parity-device", "name": body.get("deviceName", "Mac"),
                           "platform": body.get("devicePlatform", "macOS"), "lastSeenAt": None},
            })
        else:
            self.answer(503, {"message": "Sync is not served here"})

    def do_DELETE(self) -> None:
        self.answer(204)


SYNC_PORT = 47760
SYNC_EMAIL = "parity-sync@openarc.test"
SYNC_SPACE = "Synced"
SYNC_HOST = os.environ.get("OPENARC_DESKTOP_HOST", "wsl")
SYNC_DIR = "openarc-parity-sync"


class SyncServer:
    """OpenArc's own sync server (Backend) for the sync step, on the Linux build host (`parity/sync_server.sh`): an
    empty database each time, a mail sink that keeps the sign-in codes, and the server reached here on
    127.0.0.1:SYNC_PORT through ssh. The copies sign in to an account made for the step; nothing leaves the Mac and
    the build host."""

    def __init__(self):
        run(["/usr/bin/ssh", SYNC_HOST, f"mkdir -p {SYNC_DIR}/Core"])
        run(["/usr/bin/rsync", "-a", "--delete", "--exclude", "target", "--exclude", "node_modules", "--exclude", ".env",
             str(ROOT / "Backend"), str(HERE / "sync_server.sh"), f"{SYNC_HOST}:{SYNC_DIR}/"], timeout=300)
        run(["/usr/bin/rsync", "-a", "--delete", "--exclude", "target", str(ROOT / "Core" / "openarc-sync-protocol"),
             f"{SYNC_HOST}:{SYNC_DIR}/Core/"], timeout=300)
        log("Starting the sync server on the build host …")
        run(["/usr/bin/ssh", SYNC_HOST, f"{SYNC_DIR}/sync_server.sh start"], timeout=1200)
        self.tunnel = subprocess.Popen(["/usr/bin/ssh", "-N", "-o", "ExitOnForwardFailure=yes", "-L",
                                        f"127.0.0.1:{SYNC_PORT}:127.0.0.1:{SYNC_PORT}", SYNC_HOST])

        def answers():
            try:
                with urllib.request.urlopen(f"{self.url()}/v1/auth/providers", timeout=2) as answer:
                    return answer.status == 200
            except OSError:
                return False

        if not wait_until(answers, 20, 0.5):
            self.close()
            raise RuntimeError("the sync server does not answer through the tunnel")

    @staticmethod
    def url() -> str:
        return f"http://127.0.0.1:{SYNC_PORT}"

    def codes(self) -> list[str]:
        """Every sign-in code mailed so far, oldest first."""
        output = run(["/usr/bin/ssh", SYNC_HOST, f"grep -oE '\\b[0-9]{{6}}\\b' {SYNC_DIR}/mail.log || true"],
                     check=False).stdout
        return output.split()

    def close(self) -> None:
        self.tunnel.terminate()
        run(["/usr/bin/ssh", SYNC_HOST, f"{SYNC_DIR}/sync_server.sh stop"], check=False)


def overlapping_calendar(now: float) -> bytes:
    """Move the two calls from the core's noon test to the time of the request."""
    text = (ROOT / "Core/openarc-core/tests/fixtures/calendar-overlap.ics").read_text()
    date_format = "%Y%m%dT%H%M%SZ"
    offset = now - calendar.timegm(time.strptime("20261214T120000Z", date_format))

    def shifted(match: re.Match) -> str:
        stamp = calendar.timegm(time.strptime(match.group(), date_format))
        return time.strftime(date_format, time.gmtime(stamp + offset))

    return re.sub(r"\d{8}T\d{6}Z", shifted, text).replace("\n", "\r\n").encode()


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_arguments) -> None:
        pass

    def do_GET(self) -> None:
        if self.path.startswith(("/frame-click/", "/v1/shares/FrameTest")):
            self.server.frame_events.append(self.path)
            self.send_response(204 if self.path.startswith("/frame-click/") else 404)
            self.end_headers()
            return
        if self.path in ("/address-blue.html", "/address-orange.html"):
            # Give each pane its own marker. Comparing the two shells alone misses a lost key in both.
            page = self.path.removeprefix("/address-")
            body = (HERE / "pages" / page).read_bytes() + b"""<script>
document.title = "Address " + document.title;
addEventListener("keydown", event => {
    if (event.code === "KeyB" && !event.repeat && !event.ctrlKey && !event.metaKey && !event.altKey) {
        document.title += " B";
        document.body.textContent = document.title;
    }
});
</script>"""
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/direct.txt":
            body = b"OpenArc direct download test\n"
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="direct.txt"')
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/calendar-overlap.ics":
            body = overlapping_calendar(time.time())
            self.send_response(200)
            self.send_header("Content-Type", "text/calendar")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        # slow.html answers after 4 s, or `?s=` seconds, for a page that keeps loading.
        if self.path.startswith("/slow.html"):
            query = urllib.parse.parse_qs(urllib.parse.urlsplit(self.path).query)
            time.sleep(float(query.get("s", ["4"])[0]))
        # slow-download.bin trickles a file for a minute, or `?s=` seconds, for a download still under way.
        if self.path.startswith("/slow-download.bin"):
            query = urllib.parse.parse_qs(urllib.parse.urlsplit(self.path).query)
            seconds = float(query.get("s", ["60"])[0])
            chunk, step = 1024, 0.25
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", 'attachment; filename="slow-download.bin"')
            self.send_header("Content-Length", str(int(seconds / step) * chunk))
            self.end_headers()
            try:
                for _ in range(int(seconds / step)):
                    self.wfile.write(b"\0" * chunk)
                    self.wfile.flush()
                    time.sleep(step)
            except OSError:
                pass
            return
        # auth.html asks for HTTP Basic sign-in (parity / secret), as a router's or a staging site's page does.
        if self.path.startswith("/auth.html"):
            signed_in = self.headers.get("Authorization") == "Basic cGFyaXR5OnNlY3JldA=="
            body = (b"<!doctype html><title>Signed In</title><body style='background:#e8f0e8'>Signed in</body>"
                    if signed_in else b"<!doctype html><title>Sign In Needed</title><body>Sign in needed</body>")
            self.send_response(200 if signed_in else 401)
            if not signed_in:
                self.send_header("WWW-Authenticate", 'Basic realm="Parity"')
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        super().do_GET()


# MARK: - prepare


def build_tools() -> None:
    BIN.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, DEVELOPER_DIR=os.environ.get(
        "DEVELOPER_DIR", "/Applications/Xcode-27.2.0.app/Contents/Developer"))
    for tool in ("ax", "frames", "pasteboard", "dragsource", "shot", "still"):
        source = HERE / f"{tool}.swift"
        binary = BIN / tool
        # By the source's contents, not its time: checkouts share the folder, and one's older source may be newer on
        # disk than the binary another built.
        digest = hashlib.sha256(source.read_bytes()).hexdigest()
        stamp = BIN / f"{tool}.source-sha256"
        if not binary.exists() or not stamp.exists() or stamp.read_text().strip() != digest:
            log(f"Compiling {tool} …")
            run(["/usr/bin/xcrun", "swiftc", "-O", "-o", str(binary), str(source)], timeout=600, env=env)
            stamp.write_text(digest)
    # Signed with the copies' identity: the sign-ins it keeps are theirs to read without a keychain prompt.
    source, binary = HERE / "keychain.swift", BIN / "keychain"
    digest = hashlib.sha256(source.read_bytes()).hexdigest()
    stamp = BIN / "keychain.source-sha256"
    if not binary.exists() or not stamp.exists() or stamp.read_text().strip() != digest:
        log("Compiling keychain …")
        run(["/usr/bin/xcrun", "swiftc", "-O", "-o", str(binary), str(source)], timeout=600, env=env)
        run(["/usr/bin/codesign", "--force", "--sign", signing_identity(), "--timestamp=none", str(binary)])
        stamp.write_text(digest)
    own_display.build_tool(log)


class RunDisplay:
    """The lane's own screen: a virtual display beside the person's at one corner, where its copies' windows go, so
    their popovers, panels and menus open there and nothing of theirs shows on the person's screens. The run that
    started the lane makes it (`Displays`) and passes on what the display's process says and does: it moves any window
    of a copy that shows on another display there, and hands the front back from a copy that takes it, which is kept
    per step (`screen_problem`)."""

    def __init__(self, first: str, lines) -> None:
        words = first.split()
        if len(words) != 6 or words[0] != "display":
            raise RuntimeError(f"no virtual display: {first.strip()}")
        self.display_id = int(words[1])
        self.frame = tuple(int(float(value)) for value in words[2:])
        self.events: list[str] = []
        self.lines = lines
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self) -> None:
        for line in self.lines:
            log(f"screen: {line.strip()}")
            if line.startswith("origin "):
                self._move(*map(int, line.split()[1:]))
            else:
                self.events.append(line.strip())

    def _move(self, x: int, y: int) -> None:
        """Another display connected or disconnected. Keep placements on this display."""
        global WINDOW_FRAME
        self.frame = (x, y, *self.frame[2:])
        WINDOW_FRAME = (x + 80, y + 60, *WINDOW_FRAME[2:])

    def take_events(self) -> list[str]:
        events, self.events = self.events, []
        return events


class Displays:
    """The lanes' virtual displays (`parity/display.m`), all from one process, for as long as the run plays."""

    def __init__(self, count: int) -> None:
        self.process = subprocess.Popen(
            [str(BIN / "display"), *[str(WORK / "lanes" / str(lane) / "OpenArcParity") for lane in range(1, count + 1)]],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.count = count

    def hand_out(self, tell) -> None:
        """Gives each lane its display with `tell(index, line)`, and from then on what happens on it."""
        for _ in range(self.count):
            line = self.process.stdout.readline()
            if not line.startswith("display "):
                self.close()
                raise RuntimeError(f"no virtual display: {line.strip()}")
            self._pass(line, tell)
        threading.Thread(target=lambda: [self._pass(line, tell) for line in self.process.stdout], daemon=True).start()

    @staticmethod
    def _pass(line: str, tell) -> None:
        kind, index, rest = line.strip().split(" ", 2)
        tell(int(index), f"{kind} {rest}")

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.stdin.close()
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()


def prepare(source: Path, bundled: bool = False) -> None:
    if not (source / "Contents" / "Frameworks" / "OpenArc Framework.framework").exists():
        raise SystemExit(f"{source} has no Chrome engine (OpenArc Framework.framework); see docs/chrome-engine.md")
    WORK.mkdir(parents=True, exist_ok=True)
    build_tools()
    stamp = WORK / "bundled-shell.json"
    stamp.unlink(missing_ok=True)
    if bundled:
        if not (source / "Contents" / "Frameworks" / LIBRARY).is_file():
            raise SystemExit(f"{source} has no bundled GPUI shell")
    else:
        log("Building the GPUI shell …")
        subprocess.run([str(ROOT / "script" / "gpui_shell.sh"), "build"], check=True)
    gpui = Copy("gpui")
    for copy in (gpui, Copy("peer")):
        log(f"Copying {source.name} as {copy.app.name} …")
        copy.make(source, bundled)
    if bundled:
        stamp.write_text(json.dumps({c.kind: bundle_hashes(c.app) for c in (gpui, Copy("peer"))}, indent=2))
    seed(gpui)
    import_home()


def import_home() -> None:
    """Writes the import steps' browser, Cra (a Chromium browser that keeps Spaces in a file of its own), into the
    run's fixture home: its sidebar with two Spaces, a folder and two Favorites, one profile with bookmarks, history
    and a site search. Both copies read it (`OPENARC_IMPORT_HOME`), so no import touches the person's browsers."""
    home = import_home_dir()
    shutil.rmtree(home, ignore_errors=True)
    support = home / "Library" / "Application Support" / "Cra"
    profile = support / "Chromium" / "Default"
    profile.mkdir(parents=True)

    def tab(item_id: str, parent: str, page: str, title: str | None = None) -> dict:
        saved = {"savedURL": Pages.url(page), "savedTitle": page.split(".")[0].capitalize()}
        item = {"id": item_id, "parentID": parent, "children": [], "data": {"tab": {"_0": saved}}}
        if title:
            item["title"] = title
        return item

    sidebar = {
        "spaceOrder": ["READ", "PLAY"],
        "spaces": [
            {"id": "READ", "title": "Reading", "symbol": "book", "emoji": "", "pinnedContainerID": "P1",
             "favoritesContainerID": "FAV", "theme": {"colors": ["#2E7D5B"], "intensity": 0.6}},
            {"id": "PLAY", "title": "Play", "symbol": "gamecontroller", "emoji": "", "pinnedContainerID": "P2",
             "favoritesContainerID": "FAV"},
        ],
        "items": [
            {"id": "FAV", "children": ["F1", "F2"], "data": {"container": {"_0": {"favorites": {"spaceID": "READ"}}}}},
            tab("F1", "FAV", "teal.html"),
            tab("F2", "FAV", "red.html"),
            {"id": "P1", "children": ["T1", "D1"], "data": {"container": {"_0": {"pinned": {"spaceID": "READ"}}}}},
            tab("T1", "P1", "article.html", "Long read"),
            {"id": "D1", "parentID": "P1", "title": "Papers", "folderSymbol": "doc.text", "children": ["T2", "T3"],
             "data": {"folder": {}}},
            tab("T2", "D1", "blue.html"),
            tab("T3", "D1", "orange.html"),
            {"id": "P2", "children": ["T4"], "data": {"container": {"_0": {"pinned": {"spaceID": "PLAY"}}}}},
            tab("T4", "P2", "violet.html"),
        ],
    }
    (support / "sidebar.json").write_text(json.dumps(sidebar))
    (support / "Chromium" / "Local State").write_text(json.dumps(
        {"profile": {"info_cache": {"Default": {"name": "Person 1", "active_time": time.time()}}}}))
    (profile / "Preferences").write_text("{}")
    bar = [{"type": "url", "name": "Gray", "url": Pages.url("gray.html")},
           {"type": "folder", "name": "Pages", "children": [
               {"type": "url", "name": "Green", "url": Pages.url("green.html")}]}]
    roots = {"bookmark_bar": {"type": "folder", "name": "Bookmarks Bar", "children": bar},
             "other": {"type": "folder", "name": "Other Bookmarks", "children": []}}
    (profile / "Bookmarks").write_text(json.dumps({"roots": roots, "version": 1}))
    # Chromium's clock: microseconds since 1601.
    visit = int((time.time() + 11_644_473_600) * 1_000_000)
    with sqlite3.connect(profile / "History") as db:
        db.execute("CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, "
                   "typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER)")
        for index, page in enumerate(("teal.html", "peek.html", "article.html")):
            db.execute("INSERT INTO urls (url, title, visit_count, typed_count, last_visit_time, hidden) "
                       "VALUES (?, ?, 3, 1, ?, 0)", (Pages.url(page), page.split(".")[0].capitalize(), visit - index))
    with sqlite3.connect(profile / "Web Data") as db:
        db.execute("CREATE TABLE keywords (id INTEGER PRIMARY KEY, short_name TEXT, keyword TEXT, url TEXT)")
        db.execute("INSERT INTO keywords (short_name, keyword, url) VALUES ('Parity pages', 'pp', ?)",
                   (Pages.url("article.html") + "?q={searchTerms}",))
    other_browsers(home / "Library" / "Application Support")


def other_browsers(support: Path) -> None:
    """The newer sources' own layouts, each a little older than Cra's, so the welcome lists them after it in this
    order: Opera GX (a Chromium profile in its data folder itself), Yandex (a Chromium `Default`), Zen (a Firefox
    profile with its Spaces in `zen-sessions.jsonlz4`) and Orion (`favourites.plist` and a `history` database). Each
    brings a bookmark, a folder with one, and two pages of history. Settings' Bookmarks File (HTML) has no step: it
    asks for the file in a modal open panel, which a copy in the background shows only by asking for the person's
    attention."""

    def chromium(profile: Path, pages: tuple[str, ...], age: float) -> None:
        profile.mkdir(parents=True, exist_ok=True)
        (profile / "Preferences").write_text("{}")
        bar = [{"type": "url", "name": pages[0].split(".")[0].capitalize(), "url": Pages.url(pages[0])},
               {"type": "folder", "name": "Saved", "children": [
                   {"type": "url", "name": pages[1].split(".")[0].capitalize(), "url": Pages.url(pages[1])}]}]
        roots = {"bookmark_bar": {"type": "folder", "name": "Bookmarks Bar", "children": bar},
                 "other": {"type": "folder", "name": "Other Bookmarks", "children": []}}
        (profile / "Bookmarks").write_text(json.dumps({"roots": roots, "version": 1}))
        visit = int((time.time() - age + 11_644_473_600) * 1_000_000)
        with sqlite3.connect(profile / "History") as db:
            db.execute("CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, "
                       "typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER)")
            for index, page in enumerate(pages):
                db.execute("INSERT INTO urls (url, title, visit_count, typed_count, last_visit_time, hidden) "
                           "VALUES (?, ?, 2, 0, ?, 0)", (Pages.url(page), page.split(".")[0].capitalize(),
                                                         visit - index))

    def older(folder: Path, age: float) -> None:
        stamp = time.time() - age
        for file in folder.rglob("*"):
            if file.is_file():
                os.utime(file, (stamp, stamp))

    hour = 3600.0
    opera = support / "com.operasoftware.OperaGX"
    chromium(opera, ("blue.html", "orange.html"), 1 * hour)
    older(opera, 1 * hour)

    yandex = support / "Yandex" / "YandexBrowser"
    chromium(yandex / "Default", ("violet.html", "green.html"), 2 * hour)
    (yandex / "Local State").write_text(json.dumps(
        {"profile": {"info_cache": {"Default": {"name": "Person 1", "active_time": time.time() - 2 * hour}}}}))
    older(yandex, 2 * hour)

    zen = support / "zen"
    profile = zen / "Profiles" / "abcd1234.Default (release)"
    profile.mkdir(parents=True)
    (zen / "profiles.ini").write_text("[Profile0]\nName=Default (release)\nIsRelative=1\n"
                                      "Path=Profiles/abcd1234.Default (release)\nDefault=1\n")
    microseconds = int((time.time() - 3 * hour) * 1_000_000)
    with sqlite3.connect(profile / "places.sqlite") as db:
        db.executescript(
            "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, "
            "hidden INTEGER DEFAULT 0, last_visit_date INTEGER);"
            "CREATE TABLE moz_historyvisits (id INTEGER PRIMARY KEY, place_id INTEGER, visit_type INTEGER);"
            "CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, "
            "position INTEGER, title TEXT, guid TEXT);")
        for place, page in enumerate(("teal.html", "red.html"), start=1):
            db.execute("INSERT INTO moz_places VALUES (?, ?, ?, 2, 0, ?)",
                       (place, Pages.url(page), page.split(".")[0].capitalize(), microseconds - place))
            db.execute("INSERT INTO moz_historyvisits (place_id, visit_type) VALUES (?, 1)", (place,))
        db.executemany("INSERT INTO moz_bookmarks VALUES (?, ?, ?, ?, ?, ?, ?)", [
            (1, 2, None, 0, 0, "", "root________"),
            (2, 2, None, 1, 0, "toolbar", "toolbar_____"),
            (3, 1, 1, 2, 0, "Teal", "zenbookmark1"),
            (4, 2, None, 2, 1, "Saved", "zenfolder001"),
            (5, 1, 2, 4, 0, "Red", "zenbookmark2"),
        ])
    # One Space with a pinned page and an Essential, as Zen keeps them: mozlz4, here one literal LZ4 block.
    session = json.dumps({
        "spaces": [{"uuid": "{zen-space}", "name": "Zen Reading", "icon": "\U0001F4D6"}],
        "folders": [],
        "tabs": [
            {"pinned": True, "zenEssential": True, "zenWorkspace": "{zen-space}",
             "entries": [{"url": Pages.url("teal.html"), "title": "Teal"}], "index": 1},
            {"pinned": True, "zenEssential": False, "zenWorkspace": "{zen-space}",
             "entries": [{"url": Pages.url("red.html"), "title": "Red"}], "index": 1},
        ],
    }).encode()
    block = bytearray(b"mozLz40\0" + len(session).to_bytes(4, "little"))
    if len(session) < 15:
        block.append(len(session) << 4)
    else:
        block.append(0xF0)
        rest = len(session) - 15
        while rest >= 255:
            block.append(255)
            rest -= 255
        block.append(rest)
    block += session
    (profile / "zen-sessions.jsonlz4").write_bytes(bytes(block))
    older(zen, 3 * hour)

    orion = support / "Orion" / "Defaults"
    orion.mkdir(parents=True)

    def favourite(identifier: str, parent: str, kind: str, title: str, index: int, page: str | None = None) -> dict:
        entry = {"id": identifier, "parentId": parent, "type": kind, "title": title, "index": index}
        if page:
            entry["url"] = Pages.url(page)
        return entry

    with open(orion / "favourites.plist", "wb") as file:
        plistlib.dump({
            "b1": favourite("b1", "0", "bookmark", "Gray", 0, "gray.html"),
            "f1": favourite("f1", "0", "folder", "Saved", 1),
            "b2": favourite("b2", "f1", "bookmark", "Peek", 0, "peek.html"),
        }, file, fmt=plistlib.FMT_BINARY)
    seconds = time.time() - 4 * hour - 978_307_200
    with sqlite3.connect(orion / "history") as db:
        db.execute("CREATE TABLE history_items (ID INTEGER PRIMARY KEY, TITLE TEXT, URL TEXT, LAST_VISIT_TIME ANY, "
                   "VISIT_COUNT INTEGER)")
        for index, page in enumerate(("gray.html", "peek.html"), start=1):
            db.execute("INSERT INTO history_items VALUES (?, ?, ?, ?, 2)",
                       (index, page.split(".")[0].capitalize(), Pages.url(page), seconds - index))
        # Only this final import offers sites. Its loopback pages are ineligible.
        for index in range(1, 10):
            db.execute("INSERT INTO history_items VALUES (?, ?, ?, ?, ?)",
                       (index + 2, f"Site {index}", f"https://site{index}.test/", seconds - index, 20 - index))
    older(support / "Orion", 4 * hour)


def add_favorites(database: Path) -> None:
    """Adds two Favorites to the fixture's session: the agent interface has no command that makes one, and AppKit
    makes them only by a drag."""
    with sqlite3.connect(database) as connection:
        position = connection.execute("select coalesce(max(position), -1) + 1 from browser_tabs").fetchone()[0]
        for offset, (name, title) in enumerate((("red.html", "Red"), ("teal.html", "Teal"))):
            url = Pages.url(name)
            connection.execute(
                "insert into browser_tabs (id, url_string, placement, space_id, position, pinned_url_string, page_title)"
                " values (?, ?, 'app', null, ?, ?, ?)",
                (str(uuid.uuid4()).upper(), url, position + offset, url, title),
            )


def add_starter_tab(database: Path) -> None:
    """Adds the page a first launch opened to the fixture's session, the first of the first Space's Today tabs: the
    shell starts on the command bar instead, and steps on Windows and Linux carry this tab too."""
    with sqlite3.connect(database) as connection:
        space = connection.execute("select id from browser_spaces order by position limit 1").fetchone()[0]
        first = connection.execute("select min(position) from browser_tabs where placement = 'temporary' "
                                   "and space_id = ?", (space,)).fetchone()[0]
        if first is None:
            first = connection.execute("select coalesce(max(position), -1) + 1 from browser_tabs").fetchone()[0]
        # Later rows move down one by one from the end: the positions are unique.
        for (identifier,) in connection.execute("select id from browser_tabs where position >= ? "
                                                "order by position desc", (first,)).fetchall():
            connection.execute("update browser_tabs set position = position + 1 where id = ?", (identifier,))
        connection.execute(
            "insert into browser_tabs (id, url_string, placement, space_id, position, page_title, "
            "last_activity_timestamp) values (?, 'https://www.google.com/', 'temporary', ?, ?, 'Google', ?)",
            (str(uuid.uuid4()).upper(), space, first, time.time()),
        )
        # The first Space shows its second tab, Green, as every run of the scenario on every system starts.
        connection.execute("update browser_spaces set selected_tab_index = case when id = ? then 1 end", (space,))
        connection.execute("insert or replace into browser_preferences (key, value) "
                           "values ('browser.session.selectedTabIndex', '1')")


def add_bookmarks_fixture(profile: Path) -> None:
    """The bookmarks bar's fixture in a copy's engine profile: a bookmark, a folder with two, and enough long ones
    after them that the last go behind the » button."""
    bar = [{"type": "url", "name": "Gray", "url": Pages.url("gray.html")},
           {"type": "folder", "name": "Pages", "children": [
               {"type": "url", "name": "Green", "url": Pages.url("green.html")},
               {"type": "url", "name": "Orange", "url": Pages.url("orange.html")}]}]
    bar += [{"type": "url", "name": f"A long bookmark title number {index}", "url": Pages.url("blue.html")}
            for index in range(1, 6)]
    roots = {"bookmark_bar": {"type": "folder", "name": "Bookmarks Bar", "children": bar},
             "other": {"type": "folder", "name": "Other Bookmarks", "children": []},
             "synced": {"type": "folder", "name": "Mobile Bookmarks", "children": []}}
    # Every node with its id, as the engine writes them: the AppKit copy reads the file once, before the engine
    # would add them.
    ids = iter(range(1, 100))

    def number(node: dict) -> None:
        node["id"] = str(next(ids))
        for child in node.get("children", []):
            number(child)

    for root in roots.values():
        number(root)
    profile.mkdir(parents=True, exist_ok=True)
    (profile / "Bookmarks").write_text(json.dumps({"roots": roots, "version": 1}))


EASEL_FIXTURE_ID = "5A8E1C3D-7B2F-4E6A-9C1D-2F3B4A5C6D7E"


def add_easel_fixture(session: Path) -> None:
    """An Easel pinned in the first Space, in the stored format both interfaces read: a title, text in each bundled
    face, formats, a list, text shrunk to its frame, two link cards and a live one on a page of the fixture's site."""
    def text(string: str, frame: list, style: str = "body", font: str = "clean", title: bool = False,
             formats: list | None = None) -> dict:
        payload = {"string": string, "style": style, "font": font, "isTitle": title}
        if formats:
            payload["formats"] = [{"bold": False, "italic": False, "underline": False, "strikethrough": False,
                                   **format} for format in formats]
        return {"frame": frame, "content": {"text": {"_0": payload}}}

    def link(url: str, title: str, frame: list, summary: str | None = None, picture: str | None = None,
             live: bool = False) -> dict:
        payload = {"urlString": url, "title": title}
        if summary:
            payload["summary"] = summary
        if picture:
            payload["fileName"] = picture
        if live:
            payload["isLive"] = True
        return {"frame": frame, "content": {"link": {"_0": payload}}}

    objects = [
        text("Parity Easel", [[200, 40], [600, 34]], "h2", title=True),
        text("Hip in Inter", [[40, 100], [440, 62]], "h1", "hip"),
        text("Fancy Garamond", [[520, 100], [440, 68]], "h1", "fancy"),
        text("Mono Space", [[40, 180], [440, 40]], "h2", "mono"),
        text("Bold italic under struck link", [[520, 185], [440, 24]], formats=[
            {"location": 0, "length": 4, "bold": True},
            {"location": 5, "length": 6, "italic": True},
            {"location": 12, "length": 5, "underline": True},
            {"location": 18, "length": 6, "strikethrough": True},
            {"location": 25, "length": 4, "link": "https://example.com/"},
        ]),
        text("• milk\n• eggs\n1. call Ann\n2. write", [[40, 240], [300, 80]]),
        text("This long note is set smaller to fit the box it was drawn in.", [[360, 240], [160, 40]]),
        link("https://example.com/article", "An Example Article", [[560, 240], [320, 96]],
             "A page without a picture of its own."),
        link("https://example.org/", "Example Organization With a Title Long Enough to Wrap", [[40, 360], [320, 268]],
             "The page's summary, which runs on for a while so that it takes more than one line of the card.",
             "card.png"),
        link(f"http://127.0.0.1:{PORT}/blue.html", "Blue", [[400, 360], [480, 340]], live=True),
        # A picture with its text description, beside the title (`easel-picture-menu`).
        {"frame": [[830, 20], [120, 70]], "content": {"image": {"_0": {"fileName": "card.png",
                                                                       "altText": "Bands of color"}}}},
        # A live capture of the Orange tab's page, below the first screen: it starts gray and takes the page's
        # picture while the Easel shows and the page is open (`easel-live-capture`).
        {"frame": [[40, 900], [320, 200]], "content": {"capture": {"_0": {
            "fileName": "live.png", "urlString": Pages.url("orange.html"), "title": "Orange",
            "region": [[0, 0], [1, 1]], "isLive": True, "capturedAt": "2026-12-06T10:00:00Z"}}}},
    ]
    for index, item in enumerate(objects):
        item["id"] = f"00000000-0000-4000-8000-{index:012d}"
    stamp = "2026-12-06T10:00:00Z"
    document = {"id": EASEL_FIXTURE_ID, "palette": "vibrant", "usesAlignmentGuides": True, "createdAt": stamp,
                "modifiedAt": stamp, "objects": objects}
    folder = session / "Easels" / EASEL_FIXTURE_ID
    (folder / "images").mkdir(parents=True, exist_ok=True)
    (folder / "easel.json").write_text(json.dumps(document, sort_keys=True, separators=(",", ":")))
    # The card's picture: bands of color, two pixels a point.
    picture = Image.new("RGB", (640, 360), (246, 196, 83))
    draw = ImageDraw.Draw(picture)
    for band, fill in enumerate([(232, 93, 117), (91, 141, 239), (72, 187, 120)]):
        draw.rectangle([0, 90 + band * 90, 640, 180 + band * 90], fill=fill)
    picture.save(folder / "images" / "card.png")
    Image.new("RGB", (640, 400), (128, 128, 128)).save(folder / "images" / "live.png")
    url = f"openarc://easel/{EASEL_FIXTURE_ID}"
    with sqlite3.connect(session / "OpenArc.sqlite") as connection:
        position = connection.execute("select coalesce(max(position), -1) + 1 from browser_tabs").fetchone()[0]
        connection.execute(
            "insert into browser_tabs (id, url_string, placement, space_id, position, pinned_url_string, page_title,"
            " user_title_override) values (?, ?, 'spacePinned', 'default-space', ?, ?, 'Parity Easel', 'Parity Easel')",
            (str(uuid.uuid4()).upper(), url, position, url),
        )


def easel_nudge_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """After Select All from the sidebar, verify the move even for objects below the fold.
    The pictures can match when neither copy selected anything."""
    def positions(copy: Copy) -> dict[str, tuple[float, float]]:
        path = SUPPORT / f"Session-{copy.suffix}" / "Easels" / EASEL_FIXTURE_ID / "easel.json"
        return {item["id"]: tuple(item["frame"][0]) for item in json.loads(path.read_text())["objects"]}

    before = {copy.kind: positions(copy) for copy in copies}
    result = play_step(step, copies, out)
    for copy in copies:
        expected = {key: (x + step["easel_nudge"], y) for key, (x, y) in before[copy.kind].items()}
        actual = positions(copy)
        if not expected or actual != expected:
            moved = sum(actual.get(key) == point for key, point in expected.items())
            result[f"{copy.kind}_move_problem"] = (
                f"{moved} of {len(expected)} objects moved {step['easel_nudge']} points right, {len(actual)} saved")
            result.setdefault("image_differs", result["differs"])
            result["differs"] = 1.0
    return result


NOTE_FIXTURE_ID = "6B9F2D4E-8C3A-4F7B-8D2E-3A4C5B6D7E8F"


def add_note_fixture(session: Path) -> None:
    """A note pinned in the first Space, in the stored format both interfaces read, with pictures beside its text:
    one inside a sentence long enough to wrap, a tall one that makes its line taller, and two side by side."""
    def picture(width: int, height: int, fill: tuple) -> bytes:
        image = Image.new("RGB", (width, height), fill)
        ImageDraw.Draw(image).rectangle([0, 0, width - 1, height - 1], outline=(40, 40, 40))
        with __import__("io").BytesIO() as buffer:
            image.save(buffer, "PNG")
            return buffer.getvalue()

    pictures = {
        "00000000-0000-4000-9000-000000000001": picture(48, 32, (232, 93, 117)),
        "00000000-0000-4000-9000-000000000002": picture(64, 96, (91, 141, 239)),
        "00000000-0000-4000-9000-000000000003": picture(40, 40, (72, 187, 120)),
        "00000000-0000-4000-9000-000000000004": picture(40, 40, (246, 196, 83)),
    }
    ids = list(pictures)
    markdown = (f"A small picture ![](note-image:{ids[0]}) sits inside this sentence, which runs on long enough "
                f"to wrap onto the next line of the column after the picture and the words around it.\n\n"
                f"A tall one ![](note-image:{ids[1]}) makes its line taller.\n\n"
                f"Two side by side ![](note-image:{ids[2]})![](note-image:{ids[3]}) and text after them.")
    with sqlite3.connect(session / "OpenArc.sqlite") as connection:
        connection.execute("insert or replace into browser_notes (id, title, markdown, created_at, updated_at)"
                           " values (?, 'Parity Note', ?, 786700000, 786700000)", (NOTE_FIXTURE_ID, markdown))
        for image, data in pictures.items():
            connection.execute("insert or replace into browser_note_images (id, note_id, data) values (?, ?, ?)",
                               (image, NOTE_FIXTURE_ID, data))
        url = f"openarc://notes/{NOTE_FIXTURE_ID}"
        position = connection.execute("select coalesce(max(position), -1) + 1 from browser_tabs").fetchone()[0]
        connection.execute(
            "insert into browser_tabs (id, url_string, placement, space_id, position, pinned_url_string, page_title,"
            " user_title_override) values (?, ?, 'spacePinned', 'default-space', ?, ?, 'Parity Note', NULL)",
            (str(uuid.uuid4()).upper(), url, position, url),
        )


def seed(copy: Copy) -> None:
    """Writes the profile fixture with the copy's agent interface: two Spaces, pinned and temporary tabs, an empty
    folder."""
    log("Writing the profile fixture …")
    for name in (f"CEF-{SEED_SUFFIX}", f"Session-{SEED_SUFFIX}"):
        shutil.rmtree(SUPPORT / name, ignore_errors=True)
    Path(SEED_SOCKET).unlink(missing_ok=True)
    pages = Pages()
    try:
        copy.launch(SEED_SUFFIX, [f"--agent-socket={SEED_SOCKET}"])
        cli = copy.app / "Contents" / "Resources" / "bin" / "openarc"
        env = dict(os.environ, OPENARC_AGENT_SOCKET=SEED_SOCKET)

        def agent(*arguments: str):
            return run([str(cli), "--json", *arguments], env=env, timeout=60)

        if not wait_until(lambda: os.path.exists(SEED_SOCKET) and agent_ready(agent), 90, 0.5):
            raise RuntimeError("the copy's agent socket did not answer")
        for name in ("blue.html", "green.html"):
            agent("open", pages.url(name))
            agent("pin")
        for name in ("orange.html", "violet.html", "article.html"):
            agent("open", pages.url(name))
        home = agent("spaces").stdout
        log(f"Spaces: {home.strip()[:300]}")
        # An empty folder after the pinned rows, through Tabs ▸ New Folder…'s action; Return keeps its default name.
        answer = copy.control("action openarc::NewFolder")
        if answer != "ok":
            raise RuntimeError(f"New Folder… did not run: {answer}")
        pause(0.8)
        run([str(BIN / "ax"), "key", str(copy.pid), "return"], check=False)
        # The HID counts the posted key as the Mac's input: a run started soon after must not take it for the
        # person's (`play`).
        OWN_PREPARE_INPUT.write_text(str(time.time()))
        pause(0.5)
        agent("space", "new", "Work", "--color", "#3b6fd8", "--icon", "star.fill")
        agent("space", "select", "Work")
        agent("open", pages.url("gray.html"))
        agent("space", "select", first_space(home))
        log(f"Tabs: {agent('tabs').stdout.strip()[:600]}")
        # The session is written a moment after each change.
        pause(4)
    finally:
        copy.stop()
        pages.close()
    shutil.rmtree(FIXTURE, ignore_errors=True)
    FIXTURE.mkdir(parents=True)
    shutil.copytree(SUPPORT / f"Session-{SEED_SUFFIX}", FIXTURE / "Session")
    add_starter_tab(FIXTURE / "Session" / "OpenArc.sqlite")
    add_favorites(FIXTURE / "Session" / "OpenArc.sqlite")
    for name in (f"CEF-{SEED_SUFFIX}", f"Session-{SEED_SUFFIX}"):
        shutil.rmtree(SUPPORT / name, ignore_errors=True)
    log(f"Fixture: {FIXTURE / 'Session'}")


def first_space(listing: str) -> str:
    data = json.loads(listing)
    spaces = data.get("spaces", data) if isinstance(data, dict) else data
    return str(spaces[0].get("id") or spaces[0].get("title"))


def agent_ready(agent) -> bool:
    result = agent("status")
    if result.returncode != 0:
        return False
    try:
        return json.loads(result.stdout).get("windows", 0) > 0
    except (json.JSONDecodeError, AttributeError):
        return False


# MARK: - The scenario

# A step acts on both copies the same way, waits, then captures both windows. `record` captures the transition the
# action starts frame by frame for that many seconds instead of one picture after it. `menu` opens a row's context
# menu and compares its items; with `choose` it then picks that item and compares the windows after. `pointer` steps move the real pointer, or show a menu over the screen that takes the
# keyboard while it is open, and run only with --pointer.
# The sidebar's part of a frame (fractions: left, top, right, bottom), for landings measured beside a live page.
SIDEBAR_CROP = [0., 0., 0.185, 1.]

SCENARIO: list[dict] = [
    {"name": "window", "settle": 0},
    # The app menus, item for item with their shortcuts (a window title in the Window menu included).
    {"name": "app-menus", "menubar": True},
    {"name": "webkit-menu-older", "menubar": True, "system_version": "15.3", "by_name": True},
    {"name": "webkit-menu-supported", "menubar": True, "system_version": "15.4", "by_name": True},
    # Favorites: tiles above the Space, the field's fill a little stronger under the pointer. A press shows the page.
    {"name": "favorite-hover", "hover": "browser.sidebar.tab.", "label": "Teal", "wait": 0.6, "pointer": True},
    {"name": "favorite-select", "press": "browser.sidebar.tab.", "label": "Red", "settle": 1.5},
    # Command held alone a moment shows the Favorites' ⌘1–⌘8 numbers; let go, they go.
    {"name": "favorite-numbers", "flags": "cmd", "settle": 1.2},
    {"name": "favorite-numbers-gone", "flags": "", "settle": 0.8},
    {"name": "favorite-menu", "menu": "browser.sidebar.tab.", "label": "Teal", "right_click": True, "pointer": True},
    {"name": "select-pinned", "press": "browser.sidebar.tab.", "label": "Green", "settle": 1.5},
    # Over the pinned tab shown, its close button is a minus; over any other row, a cross.
    {"name": "pinned-close-hover", "hover": "browser.sidebar.tab.", "label": "Green", "inside": 120, "wait": 0.6,
     "pointer": True},
    {"name": "select-temporary", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.5},
    {"name": "tab-menu", "menu": "browser.sidebar.tab.", "label": "Orange", "pointer": True},
    # Change Icon from the row's menu: the picker in a popover at the pointer, on the popover's material.
    {"name": "icon-picker", "menu": "browser.sidebar.tab.", "label": "Orange", "choose": "Change Icon",
     "popup": True, "popup_arrow": 13, "settle": 1.0, "pointer": True},
    {"name": "pinned-tab-menu", "menu": "browser.sidebar.tab.", "label": "Blue", "pointer": True},
    {"name": "folder-menu", "menu": "browser.sidebar.folder.", "right_click": True, "pointer": True},
    {"name": "folder-rename", "menu": "browser.sidebar.folder.", "right_click": True, "choose": "Rename…",
     "settle": 0.8, "pointer": True},
    {"name": "folder-renamed", "type": "Projects\n", "settle": 1.0, "pointer": True},
    {"name": "space-menu", "menu": "browser.sidebar.space-header.", "right_click": True, "pointer": True},
    {"name": "space-dock-menu", "menu": "browser.sidebar.select-space.", "label": "Work",
     "right_click": True, "pointer": True},
    {"name": "space-rename", "menu": "browser.sidebar.space-header.", "right_click": True, "choose": "Rename Space…",
     "settle": 0.8, "pointer": True},
    {"name": "space-renamed", "type": "Reading\n", "settle": 1.0, "pointer": True},
    {"name": "duplicate-tab", "menu": "browser.sidebar.tab.", "label": "Orange", "choose": "Duplicate",
     "settle": 1.5, "pointer": True, "right_click": True},
    # The pointer resting on a row shows its tooltip after 1.48 s (the copy comes to the front for it).
    {"name": "row-tooltip", "hover": "browser.sidebar.tab.", "label": "Violet", "wait": 2.2, "pointer": True},
    {"name": "reload-tooltip", "hover": "browser.site.reload", "wait": 1.2, "pointer": True},
    {"name": "library-tooltip", "hover": "browser.sidebar.library", "wait": 1.2, "pointer": True},
    {"name": "space-tooltip", "hover": "browser.sidebar.select-space.", "wait": 1.2, "pointer": True},
    # The pointer over the sidebar brings Clear to the divider's end.
    {"name": "clear-shown", "hover": "browser.sidebar.new-tab", "wait": 0.6, "pointer": True},
    # Resting on the sidebar's edge shows its handle's line after 0.5 s.
    {"name": "edge-hover", "hover": "browser.sidebar.resize", "wait": 1.0, "pointer": True},
    # A press on the tab shown renames it in its row.
    {"name": "rename-select", "press": "browser.sidebar.tab.", "label": "Violet", "settle": 1.0},
    {"name": "rename-open", "press": "browser.sidebar.tab.", "label": "Violet", "settle": 0.6},
    {"name": "rename-typed", "type": "Reading", "settle": 1.2},
    {"name": "rename-done", "keys": ["return"], "settle": 1.0},
    # Renamed again, the sidebar hidden takes the title's field with it, and ⌘S still brings the sidebar back.
    {"name": "rename-hide-open", "press": "browser.sidebar.tab.", "label": "Reading", "settle": 0.6},
    {"name": "rename-hide", "keys": ["cmd", "s"], "settle": 1.0},
    {"name": "rename-hide-show", "keys": ["cmd", "s"], "settle": 1.0},
    {"name": "command-bar", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-typed", "type": "47731", "settle": 1.0},
    {"name": "command-bar-closed", "keys": ["escape"], "settle": 0.6},
    # Typed text an open page's address starts with completes to that address, the added part selected; Delete
    # takes the completion off and leaves the text as typed.
    {"name": "command-bar-completed-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-completed", "type": "openarc-p", "settle": 1.2},
    {"name": "command-bar-completion-removed", "keys": ["delete"], "settle": 1.0},
    {"name": "command-bar-delete-prefix", "keys": ["delete"], "settle": 0.8},
    {"name": "command-bar-delete-again", "keys": ["delete"], "settle": 0.8},
    {"name": "command-bar-complete-again", "type": "-p", "settle": 1.0},
    {"name": "command-bar-completed-closed", "keys": ["escape"], "settle": 0.6},
    # Typed text lists bookmarks and history after the open tabs; Command-Down and Command-Up move between pages,
    # searches and commands; the magnifier's menu lists the search engines and the latest searches.
    {"name": "command-bar-pages-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-pages", "type": "gr", "settle": 1.2},
    {"name": "command-bar-next-group", "keys": ["cmd", "down"], "settle": 0.6},
    {"name": "command-bar-previous-group", "keys": ["cmd", "up"], "settle": 0.6},
    # The magnifier's tooltip names its menu.
    {"name": "command-bar-search-tooltip", "hover": "browser.command.search-menu", "inside": 9, "wait": 1.2,
     "pointer": True},
    {"name": "command-bar-search-menu", "menu": "browser.command.search-menu", "menu_press": True, "pointer": True},
    {"name": "command-bar-pages-closed", "keys": ["escape"], "settle": 0.6},
    # Actions on things by name: a Space's name offers Focus on it and Move to Today in it, the Space in a chip with
    # its icon, a folder's to pin the tab into it or open it; "Open Settings" panes by name; "focus on work" goes, as
    # its top hit; Option-Command-Left comes back.
    {"name": "command-bar-named-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-named", "type": "work", "settle": 1.2},
    {"name": "command-bar-named-closed", "keys": ["escape"], "settle": 0.6},
    {"name": "command-bar-named-settings-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-named-settings", "type": "settings adv", "settle": 1.2},
    {"name": "command-bar-named-settings-closed", "keys": ["escape"], "settle": 0.6},
    # "split" stays a search first, the split commands right under it, ahead of the engine's suggestions.
    {"name": "command-bar-split-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-split", "type": "split", "settle": 1.5},
    {"name": "command-bar-split-closed", "keys": ["escape"], "settle": 0.6},
    {"name": "command-bar-go-to-space-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-go-to-space", "type": "focus on work", "settle": 1.2},
    {"name": "command-bar-went-to-space", "keys": ["return"], "settle": 1.5},
    {"name": "command-bar-back-from-space", "keys": ["alt", "cmd", "left"], "settle": 1.5},
    # Instant answers above the list: a sum and a unit conversion, worked out as they are typed.
    {"name": "answer-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answer-sum", "type": "12*(3+4)", "settle": 1.2},
    {"name": "answer-sum-closed", "keys": ["escape"], "settle": 0.6},
    {"name": "answer-conversion-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answer-conversion", "type": "10 km in miles", "settle": 1.2},
    {"name": "answer-conversion-closed", "keys": ["escape"], "settle": 0.6},
    # View ▸ Notify Me…: the sheet asking what to wait for on the page; Escape cancels it.
    {"name": "notify-me", "menubar_press": "View > Notify Me…", "gpui_action": "openarc::WatchPage", "popup": True,
     "popup_inset": 0, "settle": 1.2},
    # View ▸ New Boost from Description…: its kinds of Boosts, and why it cannot write one here.
    {"name": "describe-boost", "menubar_press": "View > New Boost from Description…",
     "gpui_action": "openarc::DescribeBoost", "popup": True, "popup_inset": 0, "settle": 1.2},
    # File ▸ Install Current Site as App…, offered for a page with a web app manifest: the sheet asking for the app's
    # name, the manifest's; Escape cancels it.
    {"name": "install-page-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "install-page", "type": "openarc-parity.localhost:47731/app.html\n", "settle": 2.5},
    {"name": "install-site", "menubar_press": "File > Install Current Site as App…",
     "gpui_action": "openarc::InstallCurrentSiteAsApp", "popup": True, "popup_inset": 0, "settle": 1.2},
    {"name": "install-page-back", "keys": ["cmd", "["], "settle": 1.5},
    {"name": "pinned-away", "press": "browser.sidebar.tab.", "label": "Blue", "settle": 1.0},
    {"name": "pinned-away-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "pinned-away-loaded", "type": "openarc-parity.localhost:47731/violet.html\n", "settle": 2.0},
    # Over a pinned tab away from its page: its icon offers the way back, its title the row.
    {"name": "pinned-icon-hover", "hover": "browser.sidebar.tab.", "label": "Violet", "inside": 18, "wait": 0.6,
     "pointer": True},
    {"name": "pinned-title-hover", "hover": "browser.sidebar.tab.", "label": "Violet", "inside": 120, "wait": 0.6,
     "pointer": True},
    # Reset all tabs in this Space: the pinned tab away from its page goes back to it.
    {"name": "space-reset", "menu": "browser.sidebar.space-header.", "right_click": True,
     "choose": "Reset all tabs in this Space", "settle": 1.5, "pointer": True},
    # Edit Pinned URL… asks for the pinned tab's page in an alert: another page makes the tab away from it (the
    # slash), its own page again brings it back.
    {"name": "edit-pinned-url", "menu": "browser.sidebar.tab.", "label": "Blue", "right_click": True,
     "choose": "Edit Pinned URL…", "settle": 1.0, "pointer": True},
    {"name": "edit-pinned-url-away", "alert_text": "openarc-parity.localhost:47731/violet.html", "settle": 1.0,
     "pointer": True},
    {"name": "edit-pinned-url-again", "menu": "browser.sidebar.tab.", "label": "Blue", "right_click": True,
     "choose": "Edit Pinned URL…", "settle": 1.0, "pointer": True},
    {"name": "edit-pinned-url-back", "alert_text": "http://openarc-parity.localhost:47731/blue.html", "settle": 1.0,
     "pointer": True},
    # A Favorite's Rename… asks for its name in an alert, as its tile has no field.
    {"name": "favorite-rename", "menu": "browser.sidebar.tab.", "label": "Teal", "right_click": True,
     "choose": "Rename…", "settle": 1.0, "pointer": True},
    {"name": "favorite-renamed", "alert_text": "Sea", "renamed_row": "browser.sidebar.tab.",
     "settle": 1.0, "pointer": True},
    {"name": "archive-window", "menubar_item": "Archive > View Archive…", "archive_sheet": False, "settle": 1.0},
    # Archive ▸ Clear Archive… asks first in the alert card, the Archive's symbol in its tile, the red button showing
    # Return and Cancel showing Esc; Escape answers Cancel.
    {"name": "alert-clear-archive", "menubar_item": "Archive > Clear Archive…", "archive_sheet": True, "settle": 1.2},
    {"name": "alert-clear-archive-cancelled", "keys": ["escape"], "archive_sheet": False, "settle": 1.0},
    {"name": "archive-window-closed", "keys": ["cmd", "w"], "post": True, "archive_closed": True, "settle": 1.0},
    # Sidebar drags with the real pointer, captured while held and after: a Today tab over the top quarter of a pinned
    # row shows the insertion line with its ring above it and lands there pinned (resting on a row's middle makes a
    # Split View in AppKit); another over a folder's row lights the folder and goes in at its top.
    {"name": "drag-to-pinned", "drag": "browser.sidebar.tab.", "label": "Violet", "by": [0, -236], "hold": True,
     "record_release": 0.6, "motion_crop": SIDEBAR_CROP, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-to-pinned-dropped", "requires_drag": "drag-to-pinned", "settle": 1.0},
    {"name": "drag-into-folder", "drag": "browser.sidebar.tab.", "label": "Orange", "into_folder": True, "hold": True,
     "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-into-folder-dropped", "requires_drag": "drag-into-folder", "settle": 1.0},
    {"name": "folder-collapse", "requires_drag": "drag-into-folder", "press": "browser.sidebar.folder.", "record": 0.6},
    {"name": "folder-expand", "requires_drag": "drag-into-folder", "press": "browser.sidebar.folder.", "record": 0.6},
    # A press on the Space's title row hides its pinned rows, and another shows them.
    {"name": "pinned-collapse", "press": "browser.sidebar.space-header.", "record": 0.6},
    {"name": "pinned-expand", "press": "browser.sidebar.space-header.", "record": 0.6},
    {"name": "select-article", "press": "browser.sidebar.tab.", "label": "A Long Article", "settle": 1.5},
    {"name": "reload", "keys": ["cmd", "r"], "record": 0.8},
    {"name": "slow-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "slow-typed", "type": "openarc-parity.localhost:47731/slow.html", "settle": 0.3},
    {"name": "slow-loading", "keys": ["return"], "record": 4.6},
    {"name": "find-open", "keys": ["cmd", "f"], "settle": 0.6},
    {"name": "find-typed", "type": "lorem", "settle": 1.0},
    {"name": "find-next", "keys": ["return"], "settle": 0.6},
    {"name": "find-closed", "keys": ["escape"], "settle": 0.6},
    # View ▸ Zoom In and Zoom to Actual Size: the page zooms and its new zoom shows at its top trailing corner for
    # five seconds, which the next step waits out.
    {"name": "zoom-in", "menubar_press": "View > Zoom In", "gpui_action": "openarc::ZoomIn", "capture": "window",
     "settle": 1.0},
    {"name": "zoom-reset", "menubar_press": "View > Zoom to Actual Size", "gpui_action": "openarc::ZoomToActualSize",
     "capture": "window", "settle": 1.0},
    {"name": "zoom-note-gone", "settle": 5.5},
    # `edge_y`: the page's leading edge on that line (points) carries the progress, rather than the whole window.
    {"name": "sidebar-hide", "keys": ["cmd", "s"], "record": 0.9, "edge_y": 650},
    # With the sidebar hidden, the pointer resting on the window's leading edge brings it out over the page.
    {"name": "hover-sidebar", "hover": "", "at": [0, 400, 8, 20], "inside": 3, "wait": 0.8, "whole_window": True,
     "pointer": True},
    # The hidden sidebar out over the page: its edge dragged from 8 pt past it, in the zone around it, widens it.
    {"name": "hover-sidebar-resize", "drag": "", "rest_at": [2, 400], "at": [5 + 228 + 8, 400, 2, 2],
     "by": [60, 0], "hold": True, "settle": 0.5, "whole_window": True, "pointer": True},
    {"name": "sidebar-show", "keys": ["cmd", "s"], "record": 0.9, "edge_y": 650},
    # Tabs ▸ Reveal Tab in Sidebar with the sidebar hidden: it floats out over the page, the tab's row in view, and
    # stays until the pointer moves; ⌘S then pins it.
    {"name": "reveal-hidden", "keys": ["cmd", "s"], "settle": 1.0},
    {"name": "reveal-tab", "menubar_press": "Tabs > Reveal Tab in Sidebar", "gpui_action": "openarc::RevealCurrentTab",
     "capture": "window", "sidebar_ax": True, "settle": 1.0},
    {"name": "reveal-pinned", "keys": ["cmd", "s"], "settle": 1.0},
    {"name": "next-space", "keys": ["cmd", "alt", "right"], "record": 1.0},
    {"name": "previous-space", "keys": ["cmd", "alt", "left"], "record": 1.0},
    # Two fingers sideways over the pages: the next Space, then back.
    {"name": "swipe-next", "swipe": [110, 400, -160], "settle": 1.0, "pointer": True},
    # On past the last Space: the swipe fills the circle with a plus (150 swipe points, 300 of scroll), and letting
    # go slides on to the new Space's page; a swipe back returns to the last Space and makes nothing.
    {"name": "swipe-new-space", "swipe": [110, 400, -360], "settle": 1.2, "pointer": True},
    {"name": "swipe-new-space-back", "swipe": [110, 400, 160], "settle": 1.0, "pointer": True},
    {"name": "swipe-back", "swipe": [110, 400, 160], "settle": 1.0, "pointer": True},
    {"name": "next-tab", "keys": ["cmd", "alt", "down"], "settle": 1.0},
    {"name": "previous-tab", "keys": ["cmd", "alt", "up"], "settle": 1.0},
    # Control-Tab with Control held: the latest tabs as cards over the page, each as its engine drew it when the
    # window left it; Tab and Shift-Tab move the choice, letting go of Control shows the chosen tab. A second
    # Control-Tab goes back to the tab before.
    {"name": "tab-switcher", "keys": ["ctrl", "tab"], "flags": "ctrl", "settle": 1.5},
    {"name": "tab-switcher-next", "keys": ["ctrl", "tab"], "settle": 0.8},
    {"name": "tab-switcher-back", "keys": ["ctrl", "shift", "tab"], "flags": "ctrl", "settle": 0.8},
    {"name": "tab-switcher-chosen", "flags": "", "settle": 1.2},
    {"name": "tab-switcher-again", "keys": ["ctrl", "tab"], "flags": "ctrl", "settle": 1.5},
    {"name": "tab-switcher-returned", "flags": "", "settle": 1.2},
    {"name": "close-tab", "keys": ["cmd", "w"], "record": 0.8},
    # A page with sound shows a speaker in its row, and the speaker mutes it.
    {"name": "audio-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "audio-playing", "type": "openarc-parity.localhost:47731/audio.html\n", "settle": 3.0},
    {"name": "audio-muted", "press": "browser.sidebar.mute-tab.", "settle": 1.0},
    # Off screen, the page with sound gets a mini player over the dock, the list ending above it; its icon brings the
    # tab back. The tab stays muted: no control here plays sound.
    {"name": "mini-player", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.5},
    # The pointer over the player grows it upward by the title row with Close (0.2 s).
    {"name": "mini-player-hover", "hover": "browser.mini-player.", "label": "Audio running", "wait": 0.8,
     "pointer": True},
    # A press held on the speaker opens the volume row under the controls (0.5 s), the slider at the tab's volume; the
    # tab stays muted and the page's tone is far below hearing.
    {"name": "mini-player-volume", "drag": "browser.mini-player.mute", "by": [0, 0], "hold": True, "hold_for": 0.9,
     "settle": 1.0, "pointer": True},
    # The app's own light appearance (View ▸ Appearance ▸ Light) over the system's dark one: the window, and the
    # volume slider as a regular `NSSlider` draws it in the light; then back to the system's.
    {"name": "appearance-light", "menubar_press": "View > Appearance > Light",
     "gpui_action": "openarc::UseLightAppearance", "capture": "window", "settle": 2.0},
    {"name": "mini-player-volume-light", "drag": "browser.mini-player.mute", "by": [0, 0], "hold": True,
     "hold_for": 0.9, "settle": 1.0, "pointer": True},
    {"name": "appearance-automatic", "menubar_press": "View > Appearance > Automatic",
     "gpui_action": "openarc::UseAutomaticAppearance", "capture": "window", "settle": 2.0},
    {"name": "mini-player-back", "press": "browser.mini-player.tab", "settle": 1.5},
    # Last, as it changes the Spaces: the folder (renamed Projects above) becomes a Space of its own.
    {"name": "folder-into-space", "menu": "browser.sidebar.folder.", "right_click": True,
     "choose": "Turn “Projects” into Space", "settle": 1.5, "pointer": True},
    # Window ▸ Open Library…: the Library in the sidebar's place, on Archived Tabs; then its sections; then Exit.
    {"name": "library-open", "menubar_press": "Window > Open Library…", "gpui_action": "openarc::ViewLibrary",
     "capture": "window", "settle": 1.2},
    # A chosen section plays its icon's motion (0.33 s).
    {"name": "library-downloads", "press": "browser.library.section.downloads", "settle": 0.8, "record": 0.6},
    # Media, with Documents, Desktop and screenshots hidden (reset_defaults): their reading would stop a copy on a
    # macOS permission prompt.
    {"name": "library-media", "press": "browser.library.section.media", "settle": 1.5},
    {"name": "library-easels", "press": "browser.library.section.easels", "settle": 0.8},
    # Spaces widen the Library on its spring.
    {"name": "library-spaces", "press": "browser.library.section.spaces", "settle": 1.0, "record": 0.8},
    # A Space card's menu is the Space's menu.
    {"name": "library-space-menu", "menu": "browser.library.space.", "right_click": True, "pointer": True},
    # A Space card dragged one place right: the Spaces' order changes.
    {"name": "library-card-drag", "drag": "browser.library.space.", "by": [262, 0], "settle": 1.2, "pointer": True},
    {"name": "library-closed", "press": "browser.library.back", "settle": 1.0},
    # Spaces ▸ Manage Spaces…: the Library on Spaces.
    {"name": "manage-spaces", "menubar_press": "Spaces > Manage Spaces…", "gpui_action": "openarc::ManageSpaces",
     "capture": "window", "settle": 1.2},
    {"name": "manage-spaces-closed", "press": "browser.library.back", "settle": 1.0},
    # A Today tab closed goes to the Archive; the Library lists it under Today, and a click brings it back.
    # In the first Space (renamed Reading above), by its identifier: a card drag reorders the Spaces, and the
    # dock's buttons carry no names.
    {"name": "archive-space", "press": "browser.sidebar.select-space.default-space", "settle": 1.2},
    # Two fingers sideways on the first Space's sidebar pull the Library in over it, here on Spaces: the cards slide
    # in on the window's own background over the sidebar, which fades in its place, and the page moves away. A swipe
    # back over the Library returns to the sidebar.
    {"name": "library-swipe-open", "swipe": [110, 400, 500], "post": True, "record": 1.2},
    {"name": "library-swipe-close", "swipe": [600, 400, -500], "post": True, "record": 1.2},
    {"name": "archive-select", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.0},
    {"name": "archive-closed", "keys": ["cmd", "w"], "settle": 1.2},
    # New Tab's menu lists the recently closed tabs, the one just closed first.
    {"name": "recently-closed-menu", "menu": "browser.sidebar.new-tab", "right_click": True, "pointer": True},
    {"name": "archive-library", "menubar_press": "Window > Open Library…", "gpui_action": "openarc::ViewLibrary",
     "capture": "window", "settle": 1.0},
    {"name": "archive-section", "press": "browser.library.section.archive", "settle": 1.0},
    {"name": "archive-restored", "press_label_only": "Orange", "settle": 1.5},
    # A Today tab held over the right half of a page not split: the page slides to the left half, keeping its size
    # and clipped, and the place it left is outlined; let go, the two pages share the window (run by name: it makes a
    # Split View). Option held, the press selects nothing, so the page under the tab stays the one shown.
    {"name": "page-aside", "drag": "browser.sidebar.tab.", "label": "Violet", "by": [760, 0], "hold": True,
     "hold_for": 0.8, "slow": True, "alt": True, "settle": 1.0, "pointer": True, "drag_extras": True},
    {"name": "page-aside-dropped", "settle": 1.5, "pointer": True, "drag_extras": True},
    # Open in Split View: Orange beside the page shown, focused; then ⌘W closes that pane.
    {"name": "split-open", "menu": "browser.sidebar.tab.", "label": "Orange", "choose": "Open in Split View",
     "right_click": True, "settle": 2.0, "pointer": True},
    # The focused pane dragged by its grip to the other side: the panes swap.
    {"name": "split-pane-drag", "drag": "browser.split.pane-bar.grip.", "at": [984, 10, 56, 8], "by": [-520, 0],
     "settle": 1.5, "pointer": True},
    {"name": "split-vertical", "menubar_press": "View > Convert to Vertical Split View",
     "gpui_action": "openarc::ToggleSplitOrientation", "capture": "window", "settle": 1.5, "pointer": True},
    {"name": "split-expanded", "menubar_press": "View > Expand Current Split",
     "gpui_action": "openarc::ExpandCurrentSplit", "capture": "window", "settle": 1.5, "pointer": True},
    {"name": "split-all-shown", "menubar_press": "View > Show All Split Panes",
     "gpui_action": "openarc::ExpandCurrentSplit", "capture": "window", "settle": 1.5, "pointer": True},
    # The split row's menu, then Rename… and its alert: the row shows the name, its panes as icon chips.
    {"name": "split-row-menu", "menu": "browser.sidebar.split.", "right_click": True, "pointer": True},
    {"name": "split-rename", "menu": "browser.sidebar.split.", "right_click": True, "choose": "Rename…",
     "settle": 1.0, "pointer": True},
    {"name": "split-renamed", "alert_text": "Pair", "renamed_row": "browser.sidebar.split.",
     "settle": 1.0, "pointer": True},
    {"name": "split-closed", "keys": ["cmd", "w"], "settle": 4.0, "pointer": True},
    # Add Split View (⌃⇧=): an empty pane beside the page under the command bar; a page chosen there takes it.
    {"name": "split-add", "menubar_press": "View > Add Split View", "gpui_action": "openarc::AddSplitView",
     "capture": "window", "settle": 1.2},
    {"name": "split-add-typed", "type": "openarc-parity.localhost:47731/violet.html\n", "settle": 2.0},
    {"name": "split-add-closed", "menubar_press": "View > Close this Split Pane",
     "gpui_action": "openarc::CloseSplitPane", "capture": "window", "settle": 1.5},
    # Tabs ▸ New Folder…: an empty folder after the pinned rows, its name a field at once; then named.
    {"name": "new-folder", "menubar_press": "Tabs > New Folder…", "gpui_action": "openarc::NewFolder",
     "capture": "window", "settle": 1.2},
    {"name": "new-folder-named", "type": "Reading\n", "settle": 1.0},
    # New Folder on a Today tab: a folder in Today, not among the pinned rows, its name a field; then named.
    {"name": "today-folder", "menu": "browser.sidebar.tab.", "label": "Violet", "choose": "New Folder",
     "right_click": True, "settle": 1.2, "pointer": True},
    {"name": "today-folder-named", "type": "Errands\n", "settle": 1.0, "pointer": True},
    # The + over the dock: its floating menu, a panel that draws its own shadow.
    {"name": "create-menu", "press": "browser.sidebar.create-space", "popup": True, "popup_inset": 0, "settle": 0.8},
    # Its motion from its button, which opens it and closes it again: it scales around its tail while it fades.
    {"name": "create-menu-open-motion", "record_popup": 0.6, "press": "browser.sidebar.create-space"},
    {"name": "create-menu-close-motion", "record_popup": 0.6, "press": "browser.sidebar.create-space"},
    # The + turns into a cross and back, the second time as the first.
    {"name": "create-glyph-cross", "record": 0.5, "press": "browser.sidebar.create-space",
     "turns": "browser.sidebar.create-space"},
    {"name": "create-glyph-plus", "record": 0.5, "press": "browser.sidebar.create-space",
     "turns": "browser.sidebar.create-space"},
    {"name": "create-glyph-cross-again", "record": 0.5, "press": "browser.sidebar.create-space",
     "turns": "browser.sidebar.create-space"},
    {"name": "create-glyph-plus-again", "record": 0.5, "press": "browser.sidebar.create-space",
     "turns": "browser.sidebar.create-space"},
    # Cancel the focused name before committing a different Space. This must leave the current tab intact.
    {"name": "new-space-cancel-open", "menubar_press": "Spaces > New Space…", "gpui_action": "openarc::NewSpace",
     "capture": "window", "settle": 1.2, "expect_control": "browser.sidebar.create-space-name", "by_name": True},
    {"name": "new-space-cancel-type", "type": "Discard me", "expect_draft": True,
     "settle": 0.8, "by_name": True},
    {"name": "new-space-cancel", "keys": ["escape"], "expect_draft": False,
     "settle": 1.0, "by_name": True},
    # Spaces ▸ New Space…: the page after the last Space; a name; Create Space.
    {"name": "new-space", "menubar_press": "Spaces > New Space…", "gpui_action": "openarc::NewSpace",
     "capture": "window", "settle": 1.2},
    {"name": "new-space-named", "type": "Errands", "settle": 0.8,
     "expect_draft": True},
    {"name": "new-space-created", "press": "browser.sidebar.create-space-confirm", "settle": 1.5,
     "expect_draft": False, "expect_space": "Errands"},
    # From the new Space's search prompt to the previous Space's page and back: the address slides back from where
    # the prompt was, then the prompt and its magnifier slide in from where the address started (0.2 s).
    {"name": "address-slide-out", "keys": ["cmd", "alt", "left"], "record": 0.6},
    {"name": "address-slide-in", "keys": ["cmd", "alt", "right"], "record": 0.6},
    # Edit Theme… from the Spaces menu, last as the swatch leaves the Space themed: the editor beside the sidebar.
    {"name": "theme-editor", "menubar_press": "Spaces > Edit Theme…", "gpui_action": "openarc::EditSpaceTheme",
     "settle": 2.0},
    # A two-color swatch chosen in it: the card and the window take the theme.
    {"name": "theme-swatch", "menubar_press": "Spaces > Edit Theme…", "gpui_action": "openarc::EditSpaceTheme",
     "settle": 2.0, "press_label": "Pink and Orange", "after_press": 1.5},
    # Capture in Portrait Mode: the page on a backdrop; Wallpaper and Site Color put the desktop picture or the site's
    # color behind it, Watermark the OpenArc mark in its corner (turned off again, as it is remembered).
    {"name": "portrait", "seeded_profile": True, "menubar_press": "File > Capture in Portrait Mode",
     "gpui_action": "openarc::CaptureInPortraitMode", "capture": "window",
     "expect_control": "browser.capture.portrait.wallpaper", "settle": 1.5},
    {"name": "portrait-wallpaper", "press": "browser.capture.portrait.wallpaper", "settle": 1.0},
    {"name": "portrait-site-color", "press": "browser.capture.portrait.site-color", "settle": 1.0},
    {"name": "portrait-watermark", "press": "browser.capture.portrait.watermark", "settle": 1.0},
    {"name": "portrait-watermark-off", "press": "browser.capture.portrait.watermark", "settle": 0.8},
    {"name": "portrait-closed", "keys": ["escape"], "settle": 0.8},
    # File ▸ New Note: an empty note in a new tab at the top of Today, the keyboard in its title; then a title, a
    # line, a heading, a list and a numbered item typed with their Markdown shortcuts; then the last word selected,
    # which shows the format bar, and made bold from it.
    {"name": "new-note", "menubar_press": "File > New Note", "gpui_action": "openarc::NewNote", "capture": "window",
     "settle": 1.5},
    {"name": "note-typed", "focus": "browser.note.title", "type": "Groceries\nBuy milk and bread today\n# Plan\n- eggs\n- butter\n1. call Ann",
     "settle": 1.5},
    {"name": "note-selected", "keys": ["shift", "alt", "left"], "settle": 1.0},
    {"name": "note-formatted", "press": "browser.note.format.bold", "settle": 1.0},
    {"name": "note-italic", "press": "browser.note.format.italic", "settle": 1.0},
    {"name": "note-bulleted", "press": "browser.note.format.bulleted", "settle": 1.0},
    # An address typed before a space becomes a link, in a new item of the list.
    {"name": "note-link-typed", "keys": ["right"], "type": "\nhttps://example.com see", "settle": 1.2},
    # The command bar finds the note by a word of its text: its title, and a line around the word.
    {"name": "note-search-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "note-search", "type": "butter", "settle": 1.5},
    {"name": "note-search-closed", "keys": ["escape"], "settle": 0.8},
    # Spelling while typing: a misspelled word gets the checker's red dots once the word after it starts.
    {"name": "note-misspelled", "keys": ["cmd", "down"], "type": "\nTher is a mispelled wrd here ", "settle": 1.5},
    # The app's commands among the typed text's rows: their symbols on tiles and their shortcuts on badges.
    {"name": "command-bar-commands-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-commands", "type": "new no", "settle": 1.5},
    {"name": "command-bar-commands-closed", "keys": ["escape"], "settle": 0.8},
    # The internal pages the text names, as actions after the commands: Open Passwords with its address.
    {"name": "command-bar-internal-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "command-bar-internal", "type": "passwords", "settle": 1.5, "ids": "browser.command.suggestion."},
    # Up stays on the first row; Command-Down twice reaches the actions, the list scrolling to Open Passwords.
    {"name": "command-bar-internal-up", "keys": ["up"], "settle": 0.6},
    {"name": "command-bar-internal-searches", "keys": ["cmd", "down"], "settle": 0.6},
    {"name": "command-bar-internal-last", "keys": ["cmd", "down"], "settle": 0.8},
    {"name": "command-bar-internal-closed", "keys": ["escape"], "settle": 0.8},
    # Control-Tab over the note: its card shows the note as the window drew it, as a page's shows the page.
    {"name": "note-switcher", "keys": ["ctrl", "tab"], "flags": "ctrl",
     "gpui_control": "action tab_switcher::ShowNextTab", "settle": 1.5},
    {"name": "note-switcher-closed", "keys": ["escape"], "flags": "",
     "gpui_control": "action tab_switcher::CancelTabSwitcher", "settle": 1.0},
    # A note of the fixture's own (`note_fixture`, run only when named, as it adds a sidebar row): pictures beside its
    # text, inside a sentence that wraps, one that makes its line taller and two side by side.
    {"name": "note-fixture", "press": "browser.sidebar.tab.", "label": "Parity Note", "settle": 2.5,
     "note_fixture": True},
    # File ▸ New Easel: a pinned tab at the end of the Space's pinned rows, its canvas with the title selected for
    # typing; the title typed, Escape leaves it selected with its handles and text menu, and Shift-arrows move it.
    {"name": "new-easel", "menubar_press": "File > New Easel", "gpui_action": "openarc::NewEasel", "capture": "window",
     "settle": 1.5},
    {"name": "easel-title-typed", "type": "Moodboard", "settle": 1.2},
    {"name": "easel-title-selected", "keys": ["escape"], "settle": 1.0},
    {"name": "easel-title-moved", "keys": ["shift", "down"], "settle": 1.0},
    # The text menu: a larger style, then each font in turn (Hip, Fancy, Mono).
    {"name": "easel-title-larger", "press_label_only": "Larger Text", "settle": 1.0},
    {"name": "easel-font-hip", "press_label_only": "Change Font", "settle": 1.0},
    {"name": "easel-font-fancy", "press_label_only": "Change Font", "settle": 1.0},
    {"name": "easel-font-mono", "press_label_only": "Change Font", "settle": 1.0},
    # Return types in the title: "- " starts a bulleted list, Return continues it and ends it on an empty item; the
    # text shrinks to keep in the title's frame. The last word takes each format in turn, then typing ends. A background
    # AppKit window takes no Command keys: those steps bring each copy to the front for its keys (`activate`), sent to
    # the text being typed even where a menu item has them (`post`), as the keys reach it before the menus.
    {"name": "easel-font-clean", "press_label_only": "Change Font", "settle": 1.0},
    {"name": "easel-title-typing", "keys": ["return"], "settle": 1.0},
    {"name": "easel-list-typed", "type": "\n- eggs\nmilk\n", "settle": 1.2},
    {"name": "easel-list-ended", "keys": ["return"], "settle": 1.0},
    {"name": "easel-word-selected", "keys": ["shift", "alt", "left"], "settle": 1.0},
    {"name": "easel-bold", "keys": ["cmd", "b"], "settle": 1.0, "activate": True, "post": True, "pointer": True},
    {"name": "easel-italic", "keys": ["cmd", "i"], "settle": 1.0, "activate": True, "post": True, "pointer": True},
    {"name": "easel-underline", "keys": ["cmd", "u"], "settle": 1.0, "activate": True, "post": True, "pointer": True},
    {"name": "easel-struck", "keys": ["cmd", "shift", "x"], "settle": 1.0, "activate": True, "post": True, "pointer": True},
    {"name": "easel-typing-done", "keys": ["escape"], "settle": 1.0},
    # The rectangle tool picked from the toolbar, then a rectangle dragged out on the canvas, and dragged away.
    {"name": "easel-tool", "press": "browser.easel.tool.rectangle", "settle": 0.8},
    {"name": "easel-rectangle", "drag": "browser.easel.canvas", "at": [420, 300, 2, 2], "by": [220, 140],
     "settle": 1.2, "pointer": True},
    {"name": "easel-rectangle-moved", "drag": "browser.easel.canvas", "at": [520, 360, 2, 2], "by": [-120, 90],
     "settle": 1.2, "pointer": True},
    # Select All: every object, outlined without handles; Shift-arrows move them together.
    {"name": "easel-select-all", "keys": ["cmd", "a"], "settle": 1.0, "activate": True, "pointer": True},
    {"name": "easel-nudged-all", "keys": ["shift", "right"], "settle": 1.0},
    # Window ▸ View Easels…: the Library's Easels, a card for the new one.
    {"name": "easel-library", "menubar_press": "Window > View Easels…", "gpui_action": "openarc::ViewEasels",
     "capture": "window", "settle": 1.2},
    {"name": "easel-library-closed", "press": "browser.library.back", "settle": 1.0},
    # Control-Tab over the Easel: its card shows the canvas as the window drew it.
    {"name": "easel-switcher", "keys": ["ctrl", "tab"], "flags": "ctrl",
     "gpui_control": "action tab_switcher::ShowNextTab", "settle": 1.5},
    {"name": "easel-switcher-closed", "keys": ["escape"], "flags": "",
     "gpui_control": "action tab_switcher::CancelTabSwitcher", "settle": 1.0},
    # An Easel of the fixture's own (`easel_fixture`, run only when named): text in Hip, Fancy and Mono, formatted
    # text, a list, text shrunk to its frame, link cards with and without a picture, and one showing its live page.
    # Select All outlines every object, Shift-arrows move them together, and a pinch zooms in on the canvas.
    {"name": "easel-fixture", "press": "browser.sidebar.tab.", "label": "Parity Easel", "settle": 3.0,
     "easel_fixture": True},
    # Over the blurred background the Easel's canvas is cut to the page's corners, the blur showing around them
    # (run only when named, as it starts both copies again).
    # A web address dragged in from another app (pointer): on the canvas it becomes a link card there.
    {"name": "drop-url-easel", "drag_url": f"http://127.0.0.1:{PORT}/violet.html", "from": [60, 720], "to": [700, 400],
     "settle": 3.0, "easel_fixture": True, "pointer": True},
    {"name": "easel-blurred", "relaunch_defaults": {"browser.settings.blurredChromeBackgroundEnabled": True},
     "settle": 3.0, "easel_fixture": True},
    {"name": "easel-blurred-solid", "relaunch_defaults": {"browser.settings.blurredChromeBackgroundEnabled": False},
     "settle": 3.0, "easel_fixture": True},
    {"name": "easel-fixture-all", "keys": ["cmd", "a"], "settle": 1.0, "easel_fixture": True, "activate": True,
     "pointer": True},
    {"name": "easel-fixture-nudged", "keys": ["shift", "right"], "settle": 1.0, "easel_fixture": True,
     "easel_nudge": 10},
    {"name": "easel-fixture-cleared", "keys": ["escape"], "settle": 1.0, "easel_fixture": True},
    # The Easel's menus, at places in the window (its objects have no elements): the row's, Share's, the canvas's,
    # and each kind of object's (text with a link, a title, a link card, a picture card, a live card's bar). A
    # secondary click selects the object under it, so the last step clears the selection again.
    {"name": "easel-row-menu", "menu": "browser.sidebar.tab.", "label": "Parity Easel", "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-share-menu", "menu": "browser.easel.share", "at": [1214, 754, 44, 44], "menu_press": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-canvas-menu", "menu": "browser.easel.canvas", "at": [400, 700, 40, 40], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-text-menu", "menu": "browser.easel.canvas", "at": [860, 204, 20, 16], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-heading-menu", "menu": "browser.easel.canvas", "at": [480, 136, 40, 20], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-title-menu", "menu": "browser.easel.canvas", "at": [728, 56, 40, 20], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-link-menu", "menu": "browser.easel.canvas", "at": [960, 300, 40, 20], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-card-menu", "menu": "browser.easel.canvas", "at": [416, 600, 40, 20], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-live-menu", "menu": "browser.easel.canvas", "at": [874, 390, 40, 16], "right_click": True,
     "easel_fixture": True, "pointer": True},
    # A picture's menu: Edit Text Description… for the fixture's described one.
    {"name": "easel-picture-menu", "menu": "browser.easel.canvas", "at": [1140, 55, 20, 16], "right_click": True,
     "easel_fixture": True, "pointer": True},
    {"name": "easel-menus-done", "keys": ["escape"], "settle": 1.0, "easel_fixture": True},
    # The Easel's tab sent to a page by its address, then Back: the Easel again, its empty page first in the tab's
    # history.
    {"name": "easel-page-open", "keys": ["cmd", "l"], "settle": 0.8, "easel_fixture": True},
    {"name": "easel-page", "type": "openarc-parity.localhost:47731/green.html\n", "settle": 2.5,
     "easel_fixture": True},
    {"name": "easel-page-back", "keys": ["cmd", "["], "settle": 2.5, "easel_fixture": True},
    {"name": "easel-fixture-zoomed", "pinch": [600, 420, 10, 0.06], "settle": 1.5, "easel_fixture": True,
     "pointer": True},
    # A page of the fixture's own site for Boosts in Violet's tab: a heading, two paragraphs and a box. The steps
    # above may already have closed Violet or left a different Space active. Start from the saved tabs.
    {"name": "boost-space", "seeded_profile": True, "agent": "run", "args": ["space", "select", "Space 1"], "settle": 1.5},
    {"name": "boost-tab", "press": "browser.sidebar.tab.", "label": "Violet", "settle": 1.0},
    {"name": "boost-page-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "boost-page", "type": "openarc-parity.localhost:47731/boost.html\n", "settle": 2.5},
    # View ▸ New Boost: the editor on the window's trailing edge, halfway down, for the page's site.
    {"name": "boost-new", "menubar_press": "View > New Boost", "gpui_action": "openarc::EditBoost", "popup": True,
     "popup_inset": 0, "settle": 1.5},
    # The page's lightness turned around, then a font from the grid: the page takes each at once.
    {"name": "boost-invert", "press": "browser.boost-editor.invert", "popup": True, "popup_inset": 0, "window": True,
     "settle": 1.5},
    {"name": "boost-font", "press": "browser.boost-editor.font.Georgia", "popup": True, "popup_inset": 0,
     "window": True, "settle": 1.5},
    # The contrast, brightness and saturation sliders under the tools; the panel grows down.
    {"name": "boost-advanced", "press": "browser.boost-editor.advanced", "popup": True, "popup_inset": 0,
     "settle": 1.0},
    # Code: the CSS and JavaScript beside the editor, the CSS taking the keyboard; a rule typed applies.
    {"name": "boost-code", "press": "browser.boost-editor.code", "popup": True, "popup_inset": 0, "settle": 1.2,
     "keep_open": True},
    {"name": "boost-css", "focus": "browser.boost-editor.css", "type": "h1 { color: teal; }", "gpui_type": True,
     "settle": 1.5},
    # The editor's title menu: Rename, Reset All Edits, Shuffle, Share Boost… and Delete.
    {"name": "boost-title-menu", "menu": "browser.boost-editor.title", "menu_press": True, "pointer": True},
    # Window ▸ View Boosts…: the Library's Boosts, the new one on its site's tile with its switch.
    {"name": "boost-library", "menubar_press": "Window > View Boosts…", "gpui_action": "openarc::ViewBoosts",
     "capture": "window", "settle": 1.5},
    # Its switch turns the Boost off: the row says so and the page shows the site's own look.
    {"name": "boost-switch", "press": "browser.library.row-switch.boost.", "settle": 1.5},
    {"name": "boost-library-closed", "press": "browser.library.back", "settle": 1.0},
    # A site with two Boosts (SEEDED_BOOSTS): both apply, the colors painted by the engine with the picture keeping
    # its own, the box squared by the second.
    {"name": "boost-two-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "boost-two", "type": "boosts.openarc-parity.localhost:47731/boost-colors.html\n", "settle": 2.5},
    # The Library lists each Boost of the site on its own row, beside the one made above.
    {"name": "boost-two-library", "menubar_press": "Window > View Boosts…", "gpui_action": "openarc::ViewBoosts",
     "capture": "window", "settle": 1.5},
    # The second one's switch turns it off and leaves the first on: the box is round again, the colors stay.
    {"name": "boost-two-switch", "press": "browser.library.row-switch.boost.PARITY-BOOST-SQUARE", "settle": 1.5},
    {"name": "boost-two-closed", "press": "browser.library.back", "settle": 1.0},
    # After split-add and split-add-typed, a first navigation with no document must return to both panes.
    {"name": "direct-new", "keys": ["cmd", "t"], "settle": 0.6, "by_name": True},
    {"name": "direct-typed", "type": Pages.url("direct.txt") + "\n", "settle": 3.0, "by_name": True,
     "download_file": "direct.txt"},
    {"name": "direct-library", "menubar_press": "Window > Open Library…", "gpui_action": "openarc::ViewLibrary",
     "capture": "window", "settle": 1.2, "by_name": True, "download_row": "direct.txt"},
    # Run last. Each interface reopens the profile the other just wrote.
    {"name": "direct-history", "relaunch_defaults": {}, "swap_profiles": True, "by_name": True,
     "menubar_press": "Window > View Downloads…", "gpui_action": "openarc::ViewDownloads",
     "capture": "window", "settle": 2.0, "download_row": "direct.txt"},
    # Two downloads, a picture and a document, each page starting its own.
    {"name": "download-picture-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "download-picture", "type": "openarc-parity.localhost:47731/download-picture.html\n", "settle": 3.0},
    {"name": "download-document-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "download-document", "type": "openarc-parity.localhost:47731/download-document.html\n",
     "settle": 3.0},
    # Window ▸ View Downloads…: each finished download shows the file itself, the picture or the document's page.
    {"name": "library-download-thumbnails", "menubar_press": "Window > View Downloads…",
     "gpui_action": "openarc::ViewDownloads", "capture": "window", "settle": 2.0},
    # A click previews the file over the window, with arrows to the other.
    {"name": "library-download-preview", "download_open": "paper.pdf", "expect": "viewer",
     "close_after_capture": True, "settle": 2.0},
    {"name": "library-download-preview-closed", "press": "browser.library.back", "settle": 1.0},
    # A click on a finished download opens it in the app the system has for it (an archive, a disk image: the run
    # takes the request instead, nothing mounts) or, for a video, a song, a picture or a PDF, in the file viewer over
    # the window; Space on the row under the pointer previews it in Quick Look.
    {"name": "download-archive-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "download-archive", "type": "openarc-parity.localhost:47731/download-archive.html\n", "settle": 3.0},
    {"name": "download-disk-image-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "download-disk-image", "type": "openarc-parity.localhost:47731/download-disk-image.html\n",
     "settle": 3.0},
    {"name": "download-video-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "download-video", "type": "openarc-parity.localhost:47731/download-video.html\n", "settle": 3.0},
    {"name": "download-open-library", "menubar_press": "Window > View Downloads…",
     "gpui_action": "openarc::ViewDownloads", "capture": "window", "settle": 2.0},
    {"name": "download-open-archive", "download_open": "archive.zip", "expect": "system"},
    {"name": "download-open-disk-image", "download_open": "Installer.dmg", "expect": "system"},
    {"name": "download-open-video", "download_open": "clip.webm", "expect": "viewer", "settle": 2.5},
    {"name": "download-viewer-closed", "download_viewer_close": True, "settle": 1.0},
    # Space with the pointer resting on the archive's row: Quick Look over the window. The GPUI copy takes the hover
    # through its control file in the background; AppKit's rows take it from the real pointer only (`--pointer`).
    {"name": "download-space-preview", "download_space": "archive.zip", "settle": 2.0},
    {"name": "download-open-library-closed", "press": "browser.library.back", "settle": 1.0},
    # The downloads tray over the Library button, then Remove from List on its newest file: it leaves the tray and
    # stays in its folder, and an older file takes its place.
    {"name": "tray-remove", "tray_remove": "paper.pdf", "settle": 1.0, "pointer": True},
    # The pointer resting on a tray row shows the file's full name at the row's trailing corner.
    {"name": "tray-tooltip", "tray_tooltip": "tall-blue.png", "pointer": True},
    # The built-in blocker: a page with an ad picture, an ad slot and a tracker pixel shows none of them, its
    # words saying the picture and the pixel were blocked.
    {"name": "blocked-page-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "blocked-page", "type": "openarc-parity.localhost:47731/blocked.html\n", "settle": 2.5},
    # The site control center (View ▸ Open Extensions) over an article on the site with two Boosts: the page's
    # tools, the extensions, a row per Boost and the site's settings, then Reader and Dark Mode for This Site from
    # their tiles, and the panel again with both lit. Dark mode is last: it stays on for the site.
    {"name": "site-controls-page-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "site-controls-page", "type": "boosts.openarc-parity.localhost:47731/article.html\n", "settle": 2.5},
    # The popover's open and close curves, each copy's window recorded with its popover.
    {"name": "site-controls-open-motion", "record_popup": 0.8, "menubar_press": "View > Open Extensions",
     "gpui_action": "openarc::OpenExtensions"},
    {"name": "site-controls-close-motion", "record_popup": 0.8, "keys": ["escape"]},
    {"name": "site-controls", "menubar_press": "View > Open Extensions", "gpui_action": "openarc::OpenExtensions",
     "settle": 1.0, "popup_arrow": 11},
    {"name": "site-controls-reader-open", "menubar_press": "View > Open Extensions",
     "gpui_action": "openarc::OpenExtensions", "settle": 1.0, "keep_open": True, "popup_arrow": 11},
    {"name": "site-controls-reader", "press": "browser.site-control.reader", "settle": 2.0},
    {"name": "site-controls-dark-open", "menubar_press": "View > Open Extensions",
     "gpui_action": "openarc::OpenExtensions", "settle": 1.0, "keep_open": True, "popup_arrow": 11},
    {"name": "site-controls-dark", "press": "browser.site-control.dark-mode", "settle": 2.0},
    {"name": "site-controls-lit", "menubar_press": "View > Open Extensions", "gpui_action": "openarc::OpenExtensions",
     "settle": 1.0, "popup_arrow": 11},
]


# `pointer` steps run only in a run that starts after this long without input on the Mac, and only while nobody
# has given input since, so they never take a person's pointer or keys.
POINTER_IDLE = 60
# When the run itself last gave input, in time.monotonic(): the input it posts counts as the Mac's input too.
_OWN_INPUT = [0.0]
# When `prepare`'s seed copy last posted a key, in time.time().
OWN_PREPARE_INPUT = WORK / "own-prepare-input"


# Why a step was not played: the lanes stopped.
CLIPBOARD_STOP = "not played: the person's clipboard changed twice, and a copy may have done it"


def input_idle() -> float:
    """Seconds since the last key or pointer input on the Mac, the run's own through the system's event stream
    included; what a background step posts to its copy does not count."""
    output = run([str(BIN / "pasteboard"), "idle"], check=False).stdout.strip()
    try:
        return float(output)
    except ValueError:
        return 0


def note_own_input() -> None:
    _OWN_INPUT[0] = time.monotonic()


def clipboard_count() -> int | None:
    """The person's clipboard's change count, which a copy's copy would move. Its contents are never read: the copies
    copy to pasteboards of their own (`Copy.pasteboard`)."""
    output = run([str(BIN / "pasteboard"), "count"], check=False).stdout.strip()
    return int(output) if output.isdigit() else None


def clipboard_changes(count: int) -> int:
    """How many changes of the person's clipboard no input explains, this one (its new count) included, over the run's
    lanes, which all see the same change."""
    path = WORK / "clipboard-changes"
    with path.open("a+") as file:
        fcntl.flock(file, fcntl.LOCK_EX)
        file.seek(0)
        seen = set(file.read().split())
        if str(count) not in seen:
            file.write(f"{count}\n")
        return len(seen | {str(count)})


def someone_uses_the_mac() -> bool:
    """Input came after the run's own last input."""
    return input_idle() + 2 < time.monotonic() - _OWN_INPUT[0]


# How far each copy's log was read for `--parity-background`'s notes.
_LOG_READ: dict[Path, os.stat_result] = {}


def start_background_monitoring() -> None:
    """Skip the previous run's output before either copy gets a chance to request activation."""
    _LOG_READ.clear()
    _LOG_READ.update((path, path.stat()) for path in lane_dir().glob("*.log"))


def background_notes() -> list[str]:
    """What the copies' `--parity-background` stopped since the last call: attention requests, activations."""
    notes = []
    for path in sorted(lane_dir().glob("*.log")):
        current = path.stat()
        previous = _LOG_READ.get(path)
        start = 0
        if previous and os.path.samestat(current, previous):
            if current.st_size == previous.st_size and current.st_mtime_ns == previous.st_mtime_ns:
                continue
            if current.st_size > previous.st_size:
                start = previous.st_size
        _LOG_READ[path] = current
        if current.st_size > start:
            with path.open("rb") as file:
                file.seek(start)
                text = file.read(current.st_size - start).decode(errors="replace")
            notes += [f"{path.stem}: {line.strip()}" for line in text.splitlines() if "parity-background:" in line]
    return notes


def record_screen_events(result: dict, display_events: list[str], notes: list[str]) -> None:
    """Keep intercepted AppKit sheet requests separate from actual window and activation problems."""
    problems = list(display_events)
    for note in notes:
        if note in ("gpui: parity-background: blocked AppKit sheet attention request",
                    "peer: parity-background: blocked AppKit sheet attention request"):
            result.setdefault("blocked_sheet_requests", []).append(note)
        else:
            problems.append(note)
    if problems:
        result["screen_problem"] = "; ".join(problems)[:500]


def check_drag_setup(step: dict, previous: list[dict], result: dict) -> None:
    """Keep the capture and any real failure, but never count a missing drag as a completed drop."""
    if drag := step.get("requires_drag"):
        action = next((item for item in reversed(previous) if item["name"] == drag), None)
        if action is None or action.get("skipped") or any(k.endswith("_problem") and k != "screen_problem"
                                                        and v for k, v in action.items()):
            result["setup_skipped"] = f"{drag} did not complete"


def needs_front(step: dict) -> bool:
    """A step that brings a copy to the front, moves the real pointer or shows a menu over the screen: the pointer
    tier, `activate`, steps marked `front`, and the ones that open Settings, About or the Task Manager, whose AppKit
    windows activate the app whatever it was started with (the Settings package's `show` does)."""
    if step.get("pointer") or step.get("activate") or step.get("front"):
        return True
    # On the run's own display the copies cannot activate (`--parity-background`) and nothing of theirs shows.
    return DISPLAY[0] is None and any(key in step for key in ("settings", "about", "account", "sync"))


def frontmost() -> tuple[int | None, str]:
    """The app in front: its pid and bundle path."""
    asn = run(["/usr/bin/lsappinfo", "front"], check=False).stdout.strip()
    info = run(["/usr/bin/lsappinfo", "info", "-only", "pid,bundlepath", asn], check=False).stdout if asn else ""
    pid, path = None, ""
    for line in info.splitlines():
        key, _, value = line.partition("=")
        value = value.strip().strip('"')
        if key.strip('"') == "pid" and value.isdigit():
            pid = int(value)
        elif key.strip('"') == "LSBundlePath":
            path = value
    return pid, path


def frontmost_pid() -> int | None:
    return frontmost()[0]


def copy_in_front() -> bool:
    """A process of a copy is in front: a browser copy, or a web app it started from its own bundle."""
    path = frontmost()[1]
    return any(str(lane_dir() / name) in path for name in ("OpenArcParity", "web-apps"))


def bring_to_front(copy: "Copy") -> None:
    """The copy active with its windows in front (`OPENARC_PARITY_ALLOW_FRONT` only)."""
    run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
         f"{copy.pid})?.activate(options: [])"], check=False)
    run([str(BIN / "ax"), "raiseall", str(copy.pid)], check=False)
    pause(0.8)


def send_to_back() -> None:
    """Finder in front again, so both copies are captured inactive."""
    run(["/usr/bin/swift", "-e", "import AppKit; NSRunningApplication.runningApplications(withBundleIdentifier: "
         "\"com.apple.finder\").first?.activate(options: [])"], check=False)
    pause(0.5)


def give_front_back(pid: int | None) -> None:
    """Puts the app that was in front before the step back there (the person's own app, never a copy)."""
    if pid:
        subprocess.run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
                        f"{pid})?.activate(options: [])"], capture_output=True, timeout=60, check=False)


def bundle_uuids(app: Path) -> dict[str, dict[str, str]]:
    """Identify the binaries in the run's copy after staging and signing, without recording the local paths."""
    binaries = {}
    for name in ("MacOS/OpenArc", f"Frameworks/{LIBRARY}", "Frameworks/OpenArc Framework.framework/OpenArc Framework",
                 "Frameworks/OpenArc Ladybird.framework/OpenArc Ladybird",
                 "Frameworks/OpenArc Ladybird.framework/Versions/Current/Helpers/ladybird-render"):
        path = app / "Contents" / name
        if path.is_file():
            output = run(["/usr/bin/dwarfdump", "--uuid", str(path)]).stdout
            binaries[name] = {arch: uid for uid, arch in re.findall(r"^UUID: ([0-9A-Fa-f-]+) \(([^)]+)\)", output, re.M)}
            if not binaries[name]:
                raise RuntimeError(f"no Mach-O UUID for {name}")
    return binaries


def bundle_hashes(app: Path) -> dict[str, str]:
    hashes = {}
    for name in bundle_uuids(app):
        digest = hashlib.sha256()
        with (app / "Contents" / name).open("rb") as binary:
            for chunk in iter(lambda: binary.read(1 << 20), b""):
                digest.update(chunk)
        hashes[name] = digest.hexdigest()
    return hashes


def app_stamp(app: Path) -> str:
    """What `app` holds: its seal covers every file in it, and its executable's signature the seal and Info.plist."""
    digest = hashlib.sha256()
    for name in ("_CodeSignature/CodeResources", "MacOS/OpenArc"):
        digest.update((app / "Contents" / name).read_bytes())
    return digest.hexdigest()


def lane_copy(kind: str) -> Copy:
    """The lane's copy, cloned from the one `prepare` made, with the lane's own identity: again only once that one
    changed."""
    copy = Copy(kind)
    source = WORK / copy.app.name
    if not source.exists():
        raise SystemExit("run `script/gpui_shell/parity.py prepare APP` first")
    if LANE:
        stamp = lane_dir() / f"{kind}.source"
        made = app_stamp(source)
        if not copy.app.exists() or not stamp.exists() or stamp.read_text() != made:
            log(f"Cloning {source.name} …")
            lane_dir().mkdir(parents=True, exist_ok=True)
            stamp.unlink(missing_ok=True)
            copy.clone(source)
            stamp.write_text(made)
    return copy


def check_bundled_shell(hashes: dict) -> None:
    stamp = WORK / "bundled-shell.json"
    prepared = json.loads(stamp.read_bytes()) if stamp.exists() else {}
    if any(prepared.get(kind) != actual for kind, actual in hashes.items()):
        raise RuntimeError("the bundled copy is missing or changed, run prepare APP --bundled-shell again")


def settle_start(copies: tuple[Copy, ...]) -> None:
    """A copy that has just started, ready for a step: its page loaded, its icons there and its window at its size,
    where AppKit puts back a saved frame a moment after launch. GPUI builds its accessibility tree on the first read."""
    for copy in copies:
        copy.place()
        wait_until(lambda: copy.elements("browser.sidebar.tab."), 10, 0.2)
        settle_both((copy,), WORK / "unused", still=1.5)
        copy.place()


def lane_lines():
    """What the run tells its lane, line by line. The end of it is the end of the run, stopped from outside: the lane
    stops as if interrupted itself, its copy with it."""
    yield from sys.stdin
    os.kill(os.getpid(), signal.SIGINT)


def lane_file(out: Path, name: str) -> Path:
    """A file about the lane itself in the report, where the lanes' steps share one folder."""
    if not LANE:
        return out / name
    (out / "lanes" / str(LANE)).mkdir(parents=True, exist_ok=True)
    return out / "lanes" / str(LANE) / name


class Chains:
    """The chains of steps a run's lanes share out among themselves (`scenes.chains`), in a file: each lane takes the
    next one whenever it is free."""

    def __init__(self, out: Path) -> None:
        self.path = out / "chains.json"

    def write(self, chains: list[list[dict]]) -> None:
        self.path.write_text(json.dumps([{"lane": 0, "steps": [step["name"] for step in chain]} for chain in chains]))

    def read(self) -> list[dict]:
        return json.loads(self.path.read_text())

    def take(self) -> list[dict]:
        """The next chain's steps, this lane's now; none when all are taken."""
        with self.path.open("r+") as file:
            fcntl.flock(file, fcntl.LOCK_EX)
            chains = json.load(file)
            chain = next((chain for chain in chains if not chain["lane"]), None)
            if chain is None:
                return []
            chain["lane"] = LANE
            file.seek(0)
            json.dump(chains, file)
            file.truncate()
        names = set(chain["steps"])
        return [step for step in SCENARIO if step["name"] in names]


def play(chains: Chains, out: Path, pointer: bool, mac_free: bool = False,
         bundled: bool = False) -> list[dict]:
    # The copy is made ready for every step of the run: the lane learns only as it goes which of them it plays.
    names = {name for chain in chains.read() for name in chain["steps"]}
    steps = [step for step in SCENARIO if step["name"] in names]
    check_frames = any(step.get("share_frames") for step in steps)
    if check_frames and (ENGINE != "chrome" or any(s["name"] not in ("window", "share-frames") for s in steps)):
        raise ValueError("run share-frames on its own with the Chrome engine")
    POINTER_RUN[0] = pointer
    gpui = lane_copy("gpui")
    peer = (lane_copy("peer"),) if any(step.get("sync") for step in steps) else ()
    copies = (gpui,)
    for copy in copies:
        copy.stop()
        copy.reset_defaults()
        # A userscript in the copy's own config folder (`~/.config/openarc-<suffix>/scripts`), for the steps that
        # name one; the file goes otherwise.
        userscript = Path.home() / ".config" / f"openarc-{copy.suffix}" / "scripts" / "parity.user.js"
        source = next((step["userscript"] for step in steps if "userscript" in step), None)
        if source:
            userscript.parent.mkdir(parents=True, exist_ok=True)
            userscript.write_text(source)
        else:
            userscript.unlink(missing_ok=True)
        # An interface theme picked in the copy's config folder, for the steps that name one; else none is.
        config = Path.home() / ".config" / f"openarc-{copy.suffix}"
        theme = next((step["interface_theme"] for step in steps if "interface_theme" in step), None)
        if theme:
            (config / "themes").mkdir(parents=True, exist_ok=True)
            (config / "themes" / "parity.json").write_text(json.dumps(theme))
            (config / "config.json").write_text(json.dumps({"theme": "parity"}))
        else:
            (config / "config.json").unlink(missing_ok=True)
        # The smoke test's plugin in the copy's config folder for the plugin steps, off until approved; else none.
        plugin = config / "plugins" / "example"
        shutil.rmtree(plugin, ignore_errors=True)
        (SUPPORT / f"Plugins-{copy.suffix}" / "plugins.json").unlink(missing_ok=True)
        if any("plugin" in step or step.get("plugin_fixture") for step in steps):
            shutil.copytree(PLUGIN_FIXTURE, plugin)
        # Settings a step needs from launch, as the AppKit copy reads its settings once; the small window for links
        # from other apps goes back to its default otherwise.
        launch_defaults = {"browser.settings.littleArcEnabled": None}
        for step in steps:
            launch_defaults.update(step.get("launch_defaults", {}))
        for key, value in launch_defaults.items():
            if value is None:
                run(["/usr/bin/defaults", "delete", copy.bundle_id, key], check=False)
            else:
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-bool", "YES" if value else "NO"])
        # Text settings a step needs, in the copy's own domain, which comes before the global one: System Settings'
        # choice for a title bar's double click this way, never the person's own.
        launch_strings = {"AppleActionOnDoubleClick": None}
        for step in steps:
            launch_strings.update(step.get("launch_strings", {}))
        for key, value in launch_strings.items():
            if value is None:
                run(["/usr/bin/defaults", "delete", copy.bundle_id, key], check=False)
            else:
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-string", value])
        # This build as the last version run and no "See what's new" card: only the card's own step shows it.
        version = plistlib.loads((copy.app / "Contents" / "Info.plist").read_bytes())["CFBundleShortVersionString"]
        run(["/usr/bin/defaults", "write", copy.bundle_id, "browser.whatsNew.lastRunVersion", "-string", f"{version} (999999)"])
        run(["/usr/bin/defaults", "delete", copy.bundle_id, "browser.whatsNew.hintVersion"], check=False)
        overrides = next((step["shortcut_overrides"] for step in steps if "shortcut_overrides" in step), None)
        if overrides:
            run(["/usr/bin/defaults", "write", copy.bundle_id, "browser.settings.shortcutOverrides", "-data",
                 json.dumps(overrides).encode().hex()])
        copy.restore_profile()
        if any(step.get("easel_fixture") for step in steps):
            add_easel_fixture(SUPPORT / f"Session-{copy.suffix}")
        if any(step.get("note_fixture") for step in steps):
            add_note_fixture(SUPPORT / f"Session-{copy.suffix}")
        if any(step.get("bookmarks_fixture") for step in steps):
            add_bookmarks_fixture(SUPPORT / f"CEF-{copy.suffix}" / "Default")
    if not bundled and not LANE:
        gpui.refresh_library()
    measured = copies + peer
    before = {copy.kind: bundle_hashes(copy.app) for copy in measured}
    lane_file(out, "before.sha256.json").write_text(json.dumps(before, indent=2))
    if bundled and not LANE:
        check_bundled_shell(before)
    lane_file(out, "binaries.json").write_text(json.dumps({copy.kind: bundle_uuids(copy.app) for copy in copies}, indent=2))
    idle = input_idle()
    try:
        prepared_at = float(OWN_PREPARE_INPUT.read_text())
    except (OSError, ValueError):
        prepared_at = 0.0
    if pointer and not mac_free and idle < POINTER_IDLE and abs(time.time() - prepared_at - idle) < 3:
        # The last input was `prepare`'s own key: the Mac stays idle for the gate's minute before pointer steps.
        log("The last input was prepare's own: waiting for the pointer gate's idle minute")
        pause(POINTER_IDLE - idle + 1)
        idle = input_idle()
    idle_at_start = idle >= POINTER_IDLE
    _OWN_INPUT[0] = time.monotonic() - idle
    pages = Pages(serve=not LANE or check_frames)
    results = []
    global WINDOW_FRAME
    try:
        # The copies' windows on the run's own display, at the same place in it as on a screen of their own.
        lines = lane_lines()
        DISPLAY[0] = RunDisplay(next(lines), lines)
        dx, dy = DISPLAY[0].frame[0], DISPLAY[0].frame[1]
        WINDOW_FRAME = (dx + 80, dy + 60, 1280, 820)
        log(f"Display {DISPLAY[0].frame}")
        # The person's app in front, which gets the front back when a copy takes it.
        person_front = frontmost_pid()
        # The person's clipboard's change count, checked after each step: the copies never touch the clipboard.
        clipboard = clipboard_count()
        start_background_monitoring()
        for copy in copies:
            environment = {"OPENARC_SYNC_BASE_URL": f"http://127.0.0.1:{PORT}"} if check_frames else {}
            copy.launch(env=environment)
            try:
                copy.find_window()
            except RuntimeError as error:
                # The first start of a fresh clone on a loaded Mac can hang in the system's checks of its signature.
                log(f"{error}: starting it again")
                copy.stop()
                copy.launch(env=environment)
                copy.find_window()
        log(f"The copy's pid {gpui.pid}, window {gpui.window}")
        settle_start(copies)
        if not FRONT_ALLOWED and copy_in_front():
            give_front_back(person_front)
        steps = chains.take()
        for index, step in enumerate(steps):
            if index == len(steps) - 1:
                steps += chains.take()
            if FRONT_ALLOWED and not mac_free and someone_uses_the_mac():
                # Someone came back to the Mac: the copies leave the front now, the rest waits for another run.
                log("Someone is using the Mac: the run stops")
                results += [{"name": rest["name"], "skipped": "someone is using the Mac: the run stopped"}
                            for rest in steps[index:]]
                break
            if needs_front(step) and not FRONT_ALLOWED:
                results.append({"name": step["name"], "skipped": "brings a copy to the front or moves the pointer "
                                "(OPENARC_PARITY_ALLOW_FRONT=1)"})
                continue
            if step.get("pointer") and not pointer:
                results.append({"name": step["name"], "skipped": "needs the Mac to itself (--pointer)"})
                continue
            if step.get("pointer") and not mac_free and (not idle_at_start or someone_uses_the_mac()):
                results.append({"name": step["name"], "skipped": "someone is using the Mac"})
                continue
            # With the front allowed, a copy a step brought forward stays there; Settings and About, whose windows
            # show whether their app is active, are captured with both copies in the background again, as the
            # background run captures them. Other steps keep the copy in front, whose keys (a page's sign-in
            # prompt) reach only a copy in front once the front is allowed.
            if FRONT_ALLOWED and not needs_front(step) and ("settings" in step or "about" in step) \
                    and copy_in_front():
                send_to_back()
            log(f"Step {step['name']}")
            started = time.monotonic()
            PHASES.clear()
            pid, path = frontmost()
            if str(WORK) not in path:
                person_front = pid
            try:
                # These groups start from the original tab list, appearance and approval state.
                # A full run may have changed all three before reaching a group.
                if step.get("seeded_profile") and any(earlier["name"] != "window" for earlier in steps[:index]):
                    for copy in copies:
                        copy.stop()
                        copy.reset_defaults()
                        copy.restore_profile()
                        if not step.get("whats_new") and "relaunch_defaults" not in step:
                            copy.launch()
                            copy.find_window()
                            settle_start((copy,))
                if step.get("share_frames"):
                    results.append(share_frames_step(copies, pages, out))
                elif ("easel_nudge" in step and results and results[-1]["name"] == "easel-fixture-all"
                        and "skipped" not in results[-1]):
                    results.append(easel_nudge_step(step, copies, out))
                else:
                    result = play_step(step, copies, out)
                    check_address_field(step, copies, result)
                    check_download_row(step, copies, result)
                    check_drag_setup(step, results, result)
                    results.append(result)
            except FrontRefused as refused:
                # Stopped before it acted: nothing came to the front.
                log(f"Step {step['name']} skipped: {refused}")
                results.append({"name": step["name"], "skipped": str(refused)})
            except Exception as error:  # noqa: BLE001 - one step's failure is reported, the run goes on
                log(f"Step {step['name']} failed: {error!r}")
                results.append({"name": step["name"], "differs": 1.0, "run_problem": repr(error)[:300]})
            # A copy that came to the front by itself (the app activating a window it opens) gives it back at once,
            # and the step is named, so it can be marked `front`.
            if not FRONT_ALLOWED and copy_in_front():
                give_front_back(person_front)
                log(f"Step {step['name']} brought a copy to the front: given back")
                results[-1]["front_problem"] = "a copy came to the front; given back"
            record_screen_events(results[-1], DISPLAY[0].take_events(), background_notes())
            # A copy that changed the person's clipboard copied past its own pasteboard. Another app, another lane or
            # the person's phone may have changed it just as well, so the first change only names the step; a second
            # one that no input explains stops every lane. `settle_clipboard` then finds out whose the changes were.
            counted, copied_alone = clipboard_count(), Stillness.copied_by_no_one()
            if clipboard is not None and counted is not None and counted != clipboard:
                person = someone_uses_the_mac() or not copied_alone
                changes = 0 if person else clipboard_changes(counted)
                results[-1]["clipboard_changed"] = f"{clipboard} -> {counted}" + (
                    "; someone used the Mac, it may be theirs" if person else "")
                log(f"!!! The person's clipboard changed during {step['name']} ({clipboard} -> {counted})"
                    + ("; someone used the Mac" if person else ": the lane stops" if changes > 1 else ""))
                if changes > 1:
                    results += [{"name": rest["name"], "skipped": CLIPBOARD_STOP} for rest in steps[index + 1:]]
                    lane_file(out, "results.json").write_text(json.dumps(results, indent=1))
                    break
            clipboard = counted if counted is not None else clipboard
            if slides := Stillness.slides():
                results[-1]["slides"] = slides
                log(f"The screens slid during {step['name']}: someone looked at the menu bar in full screen")
            results[-1]["seconds"] = round(time.monotonic() - started, 2)
            results[-1]["phases"] = {name: round(spent, 2) for name, spent in PHASES.items() if spent >= 0.005}
            # What has run so far, for a run that stops early.
            lane_file(out, "results.json").write_text(json.dumps(results, indent=1))
        # The steps skipped after the last one played, too.
        lane_file(out, "results.json").write_text(json.dumps(results, indent=1))
    finally:
        Stillness.close()
        pages.close()
        if DISPLAY[0] is not None:
            for copy in copies:
                copy.stop()
            DISPLAY[0] = None
        after = {copy.kind: bundle_hashes(copy.app) for copy in measured}
        lane_file(out, "after.sha256.json").write_text(json.dumps(after, indent=2))
        if after != before:
            raise RuntimeError("the binaries changed during the run")
    return results


def act(step: dict, copy: Copy, sent: dict | None = None) -> str | None:
    moment = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
    if "focus" in step:
        # A field takes the keyboard first, as a click in it gives it; GPUI builds a new window's tree once asked.
        wait_until(lambda: run([str(BIN / "ax"), "focus", str(copy.pid), step["focus"]], check=False).returncode == 0,
                   5, 0.5)
        pause(0.3)
    if step.get("activate"):
        # The copy comes to the front for the step's keys, then goes back behind Finder, so both windows are captured
        # inactive.
        run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
             f"{copy.pid})?.activate(options: [])"], check=False)
        pause(0.8)
    if copy.gpui and step.get("gpui_control"):
        # Keys a GPUI view with the keyboard never sees in a window in the background, as Control-Tab, which the
        # system keeps for its key view loop there: the GPUI copy takes their action through the control file.
        answer = copy.control(step["gpui_control"])
        if answer != "ok":
            return answer
    elif "keycode" in step:
        # A menu press bypasses keyboard routing. Leave translation of control characters to AppKit.
        previous, _ = frontmost()
        if not FRONT_ALLOWED or not previous or someone_uses_the_mac():
            return "keyboard test needs an idle desktop"
        target = (copy.pid, str(copy.app))
        try:
            bring_to_front(copy)
            if frontmost() != target or someone_uses_the_mac():
                return "keyboard test needs the active test window"
            moment = float(run([str(BIN / "ax"), "keycode", str(copy.pid), step["keycode"]]).stdout.split()[0])
            note_own_input()
            pause(0.5)
        finally:
            if frontmost() == target and not someone_uses_the_mac():
                give_front_back(previous)
    elif "keys" in step:
        if before := step.get("address_page_key"):
            if address_editor_open(copy) or address_pane_titles(copy) != ["Address Blue", before]:
                return "expected the two local split pages and a closed address editor before typing"
        moment = copy.keys(step["keys"], post=step.get("post", False))
    if "menubar_item" in step and not (copy.gpui and step.get("gpui_control")):
        # An app menu item pressed over accessibility, in the background.
        if run([str(BIN / "ax"), "menubarpress", str(copy.pid), step["menubar_item"]], check=False).returncode:
            return f"no menu item {step['menubar_item']!r}"
        note_own_input()
    if step.get("activate"):
        pause(0.3)
        run(["/usr/bin/swift", "-e", "import AppKit; NSRunningApplication.runningApplications(withBundleIdentifier: "
             "\"com.apple.finder\").first?.activate(options: [])"], check=False)
        pause(0.5)
    if "type" in step:
        if copy.gpui and step.get("gpui_type"):
            # A panel of the GPUI copy in the background reads keys by the Mac's layout, not the text posted with
            # them: the text goes in through the control file, as typed.
            answer = copy.control(f"type-boost-code {step['type']}")
            if answer != "ok":
                return answer
        else:
            moment = copy.type(step["type"])
    if sent is not None:
        sent[copy.kind] = moment
    if "swipe" in step and step.get("post"):
        # A trackpad swipe at a point of the window, sideways by `dx`, posted to the copy for its window: it plays
        # in the background, without the pointer.
        wx, wy, dx = step["swipe"]
        window_x, window_y, _, _ = copy.bounds()
        moment = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        run([str(BIN / "ax"), "swipe", str(copy.pid), str(window_x + wx), str(window_y + wy), str(dx),
             str(copy.window)], check=False)
        note_own_input()
        if sent is not None:
            sent[copy.kind] = moment
    elif "swipe" in step:
        # A trackpad swipe at a point of the window, sideways by `dx`: the copy comes to the front, the pointer rests
        # there and the gesture goes through the system's event stream, as a trackpad's does.
        wx, wy, dx = step["swipe"]
        window_x, window_y, _, _ = copy.bounds()
        # Active and topmost at the point, as for a pinch: the gesture goes to the window under the pointer.
        if not front_at(copy, (window_x + wx, window_y + wy)):
            return f"not in front at {(window_x + wx, window_y + wy)}"
        pause(0.3)
        move_pointer(window_x + wx, window_y + wy)
        pause(0.2)
        run([str(BIN / "ax"), "swipe", str(copy.pid), str(window_x + wx), str(window_y + wy), str(dx), str(copy.window),
             "hid"], check=False)
        note_own_input()
        moment = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        if sent is not None:
            sent[copy.kind] = moment
    if "pinch" in step:
        # A trackpad pinch at a point of the window: the copy comes to the front, the pointer rests there and the
        # gesture goes through the system's event stream, as a trackpad's does.
        wx, wy, count, amount = step["pinch"]
        window_x, window_y, _, _ = copy.bounds()
        # Active, and its window the topmost at the point: the gesture goes to the window under the pointer, which
        # was the other copy's when only the activation had come through (GPUI zoomed twice, AppKit not at all).
        if not front_at(copy, (window_x + wx, window_y + wy)):
            return f"not in front at {(window_x + wx, window_y + wy)}"
        pause(0.3)
        move_pointer(window_x + wx, window_y + wy)
        pause(0.2)
        run([str(BIN / "ax"), "pinch", str(copy.pid), str(window_x + wx), str(window_y + wy), str(count),
             str(amount)], check=False)
        note_own_input()
        pause(0.3)
        move_pointer(window_x + wx + 900, window_y + wy)
    if step.get("kill_renderers"):
        # Every page renderer of the copy ends, as a renderer that crashes does (extensions' keep running).
        listing = run(["/bin/ps", "-A", "-o", "pid=,ppid=,command="], check=False).stdout
        for line in listing.splitlines():
            pid, ppid, command = line.split(None, 2)
            if int(ppid) == copy.pid and "--type=renderer" in command and "--extension-process" not in command:
                os.kill(int(pid), signal.SIGKILL)
    if "alert_text" in step:
        # An alert's text field, then its OK: background key events never reach a modal alert's field.
        filled = wait_until(lambda: run([str(BIN / "ax"), "fillfield", str(copy.pid), step["alert_text"]],
                                        check=False).returncode == 0, 5, 0.5)
        if not filled or run([str(BIN / "ax"), "presslabel", str(copy.pid), "OK"], check=False).returncode:
            return "no alert to fill"
        note_own_input()
        if prefix := step.get("renamed_row"):
            # Pressing OK alone does not prove the alert received the text.
            title = step["alert_text"]
            if not wait_until(lambda: any(e["label"].endswith(title) for e in copy.elements(prefix)), 5, 0.3):
                return f"no {prefix} row renamed to {title!r}"
    if "press_label_only" in step:
        # A control AppKit gives no identifier, by its label; GPUI builds a new tree once a client asks.
        pressed = wait_until(lambda: run([str(BIN / "ax"), "presslabel", str(copy.pid), step["press_label_only"]],
                                         check=False).returncode == 0, 5, 0.5)
        note_own_input()
        if not pressed:
            return f"no button {step['press_label_only']!r}"
    if "flags" in step:
        # The modifier keys held change after the step's keys: `ctrl` holds Control on, "" lets go of it.
        run([str(BIN / "ax"), "flags", str(copy.pid)] + ([step["flags"]] if step["flags"] else []))
        note_own_input()
    if "press" in step:
        # Rows match by title: each interface gives a restored tab an id of its own.
        def matching() -> list[dict]:
            return [e for e in copy.elements(step["press"]) if e["label"].startswith(step.get("label", ""))]
        elements = matching()
        if not elements:
            # GPUI fills a new popover's accessibility tree over a moment after the first client asks.
            wait_until(lambda: bool(matching()), 4, 0.5)
            elements = matching()
        if not elements:
            return f"no element {step['press']}* labelled {step.get('label')!r}"
        if sent is not None and step.get("peek") == "press":
            sent[copy.kind] = copy.timed_press(elements[0]["id"])
        elif not copy.press(elements[0]["id"]):
            return f"pressing {elements[0]['id']} failed"
    return None


def menu_items(step: dict, copy: Copy, fallback: list | None = None) -> list[str] | str:
    """Opens the row's context menu, reads its items and closes it. An element AppKit lists no accessibility for
    takes the other copy's frame (`fallback`): both lay out alike."""
    elements = shown_first([e for e in copy.elements(step["menu"]) if e["label"].startswith(step.get("label", ""))])
    if fallback and (not elements or "at" in step):
        # `at` names a place in the window, for what has no element of its own (an Easel's objects).
        elements = [{"id": "", "frame": fallback}]
    if not elements:
        return f"no element {step['menu']}* labelled {step.get('label')!r}"
    # AppKit's rows show their menu through accessibility; GPUI's take a right click, which cua-driver delivers to
    # the background window (an event posted to the process does not reach it).
    shown = False
    if step.get("menu_press") and elements[0]["id"]:
        # A control whose press shows its menu, as the command bar's magnifier.
        shown = copy.press(elements[0]["id"])
    elif not step.get("right_click"):
        shown = run([str(BIN / "ax"), "showmenu", str(copy.pid), elements[0]["id"]], check=False).returncode == 0
        note_own_input()
    if not shown:
        x, y, width, height = elements[0]["frame"]
        window_x, window_y, window_width, _ = copy.bounds()
        # cua-driver takes the point in its screenshot's pixels.
        shot = cua("get_window_state", {"pid": copy.pid, "window_id": copy.window, "include_accessibility_tree": False,
                                        "screenshot_out_file": str(lane_dir() / "menu-scale.png")})
        scale = shot.get("screenshot_width", window_width) / window_width
        # A control without an element whose press shows its menu takes a click there (the Easel's Share).
        cua("click" if step.get("menu_press") else "right_click",
            {"pid": copy.pid, "window_id": copy.window,
             "x": (x + width / 2 - window_x) * scale, "y": (y + height / 2 - window_y) * scale})
        note_own_input()
    items: list[str] = []
    for _ in range(10):
        pause(0.3)
        items = run([str(BIN / "ax"), "menuitems", str(copy.pid)], check=False).stdout.splitlines()
        if items:
            break
    if "choose" in step:
        if FRONT_ALLOWED and step.get("popup"):
            # What the item opens shows at the pointer, which a person's right click left on the row.
            x, y, width, height = elements[0]["frame"]
            move_pointer(x + width / 2, y + height / 2)
        chosen = run([str(BIN / "ax"), "menupress", str(copy.pid), step["choose"]], check=False).returncode == 0
        note_own_input()
        if not chosen:
            copy.keys(["escape"])
            return f"no menu item {step['choose']!r}"
    else:
        copy.keys(["escape"])
    pause(0.4)
    # A separator at a menu's ends or after another draws nothing: AppKit's context menus read over accessibility can
    # end with one the menu does not show.
    drawn: list[str] = []
    for item in items:
        if item != "—" or (drawn and drawn[-1] != "—"):
            drawn.append(item)
    while drawn and drawn[-1] == "—":
        drawn.pop()
    return drawn or "no menu opened"


# A still step compares where each window comes to rest: after its pause, each window is captured until it stays the
# same for STILL_FOR seconds, for at most STILL_WAIT more. What arrives late (a search engine's suggestions over the
# network, a frame of a background copy on an idle Mac) then shows in both.
STILL_FOR = 0.75
STILL_WAIT = 4.0


@functools.cache
def capture_tool(name: str) -> str:
    """A tool that asks the system for pictures of windows. The system's capture service tells its clients apart by the
    path of their program: of two that run at one path at once, one never gets its answer. So each lane has its own."""
    if not LANE:
        return str(BIN / name)
    own = lane_dir() / "bin" / name
    own.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(BIN / name, own)
    return str(own)


class Stillness:
    """The run's stillness watch and its windows' pictures (`parity/still.swift`), one process for the whole run."""

    process: subprocess.Popen | None = None
    # A press held in a thread of its own asks while the window is pictured.
    lock = threading.Lock()

    @classmethod
    def shot(cls, window: str, path: str) -> bool:
        """A window's picture, as `screencapture -x -o -l` writes it; False when only that can."""
        with phase("capture"):
            return cls.request(f"shot {window} {path}") == "shot"

    @classmethod
    def home(cls) -> None:
        """Waits while the screens are out of their place (`Beacon` in still.swift)."""
        if DISPLAY[0] is not None:
            with phase("still"):
                cls.request("home")

    @classmethod
    def slides(cls) -> int:
        """How often the screens slid since this was last asked."""
        answer = cls.request("slides").split()
        return int(answer[1]) if answer[0] == "slides" else 0

    @classmethod
    def copied_by_no_one(cls) -> bool:
        """Whether the person's clipboard changed since this was last asked without a key or a click of theirs."""
        return cls.request("copied") != "copied 0"

    @classmethod
    def ask(cls, target: str, still: float, most: float) -> str:
        """`still SECONDS`, `moving SECONDS`, or an error, for a window's number or `app:PID`."""
        return cls.request(f"{target} {still} {most}")

    @classmethod
    def request(cls, line: str) -> str:
        if DISPLAY[0] is None:
            return "error no display of the run's own"
        with cls.lock:
            if cls.process is None or cls.process.poll() is not None:
                cls.process = subprocess.Popen([capture_tool("still"), str(DISPLAY[0].display_id)],
                                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
            try:
                cls.process.stdin.write(line + "\n")
                cls.process.stdin.flush()
                return cls.process.stdout.readline().strip() or "error the watch ended"
            except OSError as error:
                return f"error {error}"

    @classmethod
    def close(cls) -> None:
        if cls.process is not None:
            cls.process.kill()
            cls.process.wait()
            cls.process = None


@timed("still")
def settle_both(copies: tuple[Copy, ...], scratch: Path, step: dict | None = None, still: float | None = None) -> None:
    """Waits until both windows stay the same for a moment. With a step whose capture lays the copy's other windows
    over its window (`composite`), those count too: a docking DevTools window still moving over it."""
    for copy in copies:
        target = f"app:{copy.pid}" if step and step.get("composite") else str(copy.window)
        answer = Stillness.ask(target, STILL_FOR if still is None else still, STILL_WAIT)
        if answer.startswith("error"):
            # A window that opened again since: its number changed, or it has not come on screen yet.
            log(f"{answer}: comparing captures instead")
            settle_by_captures((copy,), scratch, step)


def settle_by_captures(copies: tuple[Copy, ...], scratch: Path, step: dict | None = None) -> None:
    last: dict[str, tuple[bytes, float]] = {}
    deadline = time.monotonic() + STILL_WAIT
    while time.monotonic() < deadline:
        now = time.monotonic()
        for copy in copies:
            path = scratch.with_suffix(f".{copy.kind}.png")
            if step and step.get("composite"):
                picture = capture_step_window(step, copy, path).read_bytes()
            else:
                picture = copy.capture(path).read_bytes()
            seen = last.get(copy.kind)
            if seen is None or seen[0] != picture:
                last[copy.kind] = (picture, now)
        if all(copy.kind in last and now - last[copy.kind][1] >= STILL_FOR for copy in copies):
            break
        pause(0.25)
    for copy in copies:
        scratch.with_suffix(f".{copy.kind}.png").unlink(missing_ok=True)


def click_at(x: float, y: float) -> None:
    """A click of the real pointer at a point of the screen."""
    run(["/usr/bin/swift", "-e", "import CoreGraphics; import Foundation\n"
         f"let p = CGPoint(x: {x}, y: {y})\n"
         "for t in [CGEventType.leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, "
         "mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap); "
         "usleep(30000) }"], check=False)
    note_own_input()
    pause(0.6)


def park_pointer() -> None:
    """The pointer away from both windows, right of them, where it hovers nothing a later step captures: over a page
    it would light a row that comes in under it (a command bar's) in one copy, which tracks it, and not the other."""
    move_pointer(WINDOW_FRAME[0] + WINDOW_FRAME[2] + 100, WINDOW_FRAME[1] + 400)


def move_pointer(x: float, y: float) -> None:
    """Moves the real pointer, as a person's hand does: the window under it gets the move."""
    run(["/usr/bin/swift", "-e", "import CoreGraphics; CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, "
         f"mouseCursorPosition: CGPoint(x: {x}, y: {y}), mouseButton: .left)?.post(tap: .cghidEventTap)"])
    note_own_input()


def shown_first(elements: list[dict]) -> list[dict]:
    """Elements in the window's frame first: GPUI lays out every Space's sidebar page for assistive technology, as
    AppKit does, so a control of a page out of sight shares its identifier with the shown one's."""
    x, y, width, height = WINDOW_FRAME

    def inside(element: dict) -> bool:
        ex, ey, ew, eh = element["frame"]
        return x <= ex + ew / 2 <= x + width and y <= ey + eh / 2 <= y + height
    return sorted(elements, key=lambda element: not inside(element))


def hover_frame(step: dict, copies: tuple[Copy, ...]) -> list | None:
    """Where the element is: both windows lay out alike, and AppKit lists no header button over accessibility.
    `at` gives a place in the window instead, in points from its top left corner, for what has no element. Where two
    rows share a label (a pinned tab and a Today tab of one page), `pick` takes the "top" or "bottom" one on screen."""
    if "at" in step:
        x, y, width, height = step["at"]
        return [WINDOW_FRAME[0] + x, WINDOW_FRAME[1] + y, width, height]
    for copy in reversed(copies):
        elements = shown_first([e for e in copy.elements(step["hover"]) if e["label"].startswith(step.get("label", ""))])
        if elements and step.get("pick") in ("top", "bottom"):
            x, y, width, height = WINDOW_FRAME
            shown = sorted((e for e in elements if e["frame"] and x <= e["frame"][0] + e["frame"][2] / 2 <= x + width
                            and y <= e["frame"][1] + e["frame"][3] / 2 <= y + height), key=lambda e: e["frame"][1])
            elements = (shown[:1] if step["pick"] == "top" else shown[-1:]) or elements
        if elements:
            return elements[0]["frame"]
    return None


def hover_capture(step: dict, copy: Copy, frame: list, path: Path) -> str | None:
    """Brings the copy to the front, rests the real pointer on the element, waits and captures the screen around
    it: a tooltip is a window of its own."""
    # By process: an Apple event to the copy can wait on it for minutes.
    run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
         f"{copy.pid})?.activate(options: [])"], check=False)
    pause(1.0)
    x, y, width, height = frame
    # Into a row a little, or into a button's middle, or where the step says.
    inside = step.get("inside", min(40, width / 2))
    move_pointer(x + inside - 2, y + height / 2)
    pause(0.1)
    move_pointer(x + inside, y + height / 2)
    pause(step.get("wait", 2.0))
    if step.get("whole_window"):
        copy.capture(path)
    else:
        extra = step.get("capture_beside", (300, 120))
        capture_region(copy, x - 60, y - 60, width + extra[0], height + extra[1], path)
    park_pointer()
    pause(0.8)
    return None


# Room NSPopover's window leaves around its card for the shadow, in points.
MARGIN_OF_POPOVERS = 13


def open_link_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """A link another app opens with each copy (`open -g -a`, so neither comes forward): the window it opens in, the
    small window's or the browser window's, captured."""
    name = step["name"]
    result: dict = {"name": name}
    before = {copy.kind: {w["window_id"] for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])}
              for copy in copies}
    for copy in copies:
        run(["/usr/bin/open", "-g", "-a", str(copy.app), Pages.url(step["open_link"])])
    pause(step.get("settle", 2.0))
    settle_both(copies, out / f"{name}.settle")
    shots = {}
    for copy in copies:
        windows = [w for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])
                   if w["window_id"] not in before[copy.kind] and w.get("is_on_screen") and w.get("layer") == 0
                   and w["bounds"]["width"] > 300 and w.get("title") != "OpenArc Engine Host"]
        new = max(windows, key=lambda w: w["bounds"]["width"] * w["bounds"]["height"], default=None)
        result[f"{copy.kind}_window"] = "new" if new else "main"
        path = out / f"{name}.{copy.kind}.png"
        if new:
            run(["/usr/sbin/screencapture", "-x", "-o", f"-l{new['window_id']}", str(path)])
            result[f"{copy.kind}_frame"] = [round(new["bounds"][key]) for key in ("width", "height")]
        else:
            copy.capture(path)
        shots[copy.kind] = path
    result.update(compare(name, shots["gpui"], out))
    if reference(name, "window", result.get("gpui_window")) != result.get("gpui_window"):
        result["differs"] = 1.0
    return result


def capture_popups(name: str, copies: tuple, out: Path, inset: float = MARGIN_OF_POPOVERS, close: bool = True,
                   gpui_arrow: float = 0, screen: bool = False) -> dict:
    """The popover each copy shows: its picture, and where it sits from the window's origin. Escape closes it, unless
    the next steps work in it (`keep_open`). A GPUI popover draws its arrow inside its window, `gpui_arrow` points
    above the card; NSPopover draws it in the margin the card is cut from. `screen` takes the screen where the
    popover lies, as a person sees it with its copy in front: its glass over the window behind it."""
    result: dict = {}
    shots, placed = {}, {}
    for copy in copies:
        popup = copy.popup()
        if not popup:
            result[f"{copy.kind}_problem"] = "no popover"
            continue
        window_x, window_y, _, _ = copy.bounds()
        b = popup["bounds"]
        placed[copy.kind] = [round(b["x"] - window_x), round(b["y"] - window_y), round(b["width"]), round(b["height"])]
        path = out / f"{name}.{copy.kind}.png"
        if screen:
            region = ",".join(str(round(value)) for value in (b["x"], b["y"], b["width"], b["height"]))
            run(["/usr/sbin/screencapture", "-x", f"-R{region}", str(path)])
        else:
            run(["/usr/sbin/screencapture", "-x", "-o", f"-l{popup['window_id']}", str(path)])
        # A popover's window carries room for its shadow around the card, and its capture can take in the window
        # it points from too: keep the card.
        inset_here = inset if not copy.gpui else 0
        window = copy.bounds()
        frame = (b["x"], b["y"], b["width"], b["height"])
        image = Image.open(path)
        left, top = frame[0], frame[1]
        width = frame[2]
        if image.width > frame[2] * 2 + 4:
            left, top = min(frame[0], window[0]), min(frame[1], window[1])
            width = max(frame[0] + frame[2], window[0] + window[2]) - left
        scale = image.width / width
        card = (frame[0] + inset_here - left, frame[1] + inset_here - top, frame[2] - 2 * inset_here,
                frame[3] - 2 * inset_here)
        if copy.gpui and gpui_arrow:
            card = (card[0], card[1] + gpui_arrow, card[2], card[3] - gpui_arrow)
        image.crop(tuple(round(value * scale) for value in (card[0], card[1], card[0] + card[2],
                                                             card[1] + card[3]))).save(path)
        shots[copy.kind] = path
    for copy in copies if close else ():
        copy.keys(["escape"])
    result["popup"] = placed
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


def press_hold_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """A press held on an element and let go, in each copy's window in the background: cua-driver posts the press,
    the rest and the release to the window, so neither the pointer nor the front moves. Each copy presses its own
    element (the two lists may order rows apart). The window is recorded frame by frame meanwhile, and captured whole
    every moment of the hold; the step compares the captures `held_at` ms after each window's own first moving frame
    (the press at rest), shows the element's band at rest and held in both (`<step>.band.png`), and plots how far
    each window is from its picture before the press, frame by frame (0 at rest, 1 at the deepest), as the press goes
    down, rests and comes back. `inside` places the press that far into the element from its leading edge,
    `inside_from_end` from its trailing edge; `drag_by` carries it that far (points) before the release."""
    name = step["name"]
    result: dict = {"name": name}
    hold = step.get("hold_for", 1.0)
    bx, by = step.get("drag_by", (0, 0))
    frames_dir = out / "frames" / name
    shutil.rmtree(frames_dir, ignore_errors=True)
    held_dir = out / "frames" / f"{name}-held"
    shutil.rmtree(held_dir, ignore_errors=True)
    sent: dict = {}
    bands: dict = {}
    for copy in copies:
        frame = hover_frame({"hover": step["press_hold"], "label": step.get("label", ""),
                             **{key: step[key] for key in ("at", "pick") if key in step}}, (copy,))
        if frame is None:
            result[f"{copy.kind}_problem"] = f"no element {step['press_hold']}*"
            continue
        x, y, width, height = frame
        px_ = x + width - step["inside_from_end"] if "inside_from_end" in step else x + step.get("inside", width / 2)
        py_ = y + height / 2
        wx, wy, ww, _ = copy.bounds()
        bands[copy.kind] = (x - wx, y - wy, width, height)
        shot = cua("get_window_state", {"pid": copy.pid, "window_id": copy.window, "include_accessibility_tree": False,
                                        "screenshot_out_file": str(lane_dir() / "window-scale.png")})
        scale = shot.get("screenshot_width", ww) / ww
        copy.capture(out / f"{name}.{copy.kind}.rest.png")
        recorder = start_recorder(0.8, frames_dir, copy, until_told=True)
        if not recorder:
            result[f"{copy.kind}_problem"] = "the frame recorder did not start"
            continue
        sent[copy.kind] = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        failure: list = []

        def press(copy=copy, scale=scale, px_=px_, py_=py_, wx=wx, wy=wy):
            try:
                cua("drag", {"pid": copy.pid, "window_id": copy.window, "from_x": (px_ - wx) * scale,
                             "from_y": (py_ - wy) * scale, "to_x": (px_ + bx - wx) * scale,
                             "to_y": (py_ + by - wy) * scale, "duration_ms": int(hold * 1000),
                             "steps": max(2, int(hold * 20)), "delivery_mode": "background",
                             "post_action_wait": "none"})
            except RuntimeError as error:
                failure.append(str(error)[:300])

        presser = threading.Thread(target=press)
        presser.start()
        # Whole captures through the hold, named by when they were taken, for the held picture at full size.
        (held_dir / copy.kind).mkdir(parents=True, exist_ok=True)
        while presser.is_alive():
            moment = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
            copy.capture(held_dir / copy.kind / f"{moment:.1f}.png")
        presser.join()
        if failure:
            result[f"{copy.kind}_problem"] = failure[0]
        note_own_input()
        recorder.communicate("\n", timeout=60)
        pause(step.get("settle", 1.0))
    held_at = step.get("held_at", 600)
    curves: dict = {}
    shots: dict = {}
    for copy in copies:
        files = sorted((frames_dir / str(copy.window)).glob("*.png"), key=lambda f: float(f.stem))
        if len(files) < 2 or copy.kind not in sent:
            result[f"{copy.kind}_problem"] = result.get(f"{copy.kind}_problem") or f"{len(files)} frames"
            continue
        # Measured on the pressed element's band: a page the press shows changes far more of the window.
        band = bands.get(copy.kind)
        window_width = copy.bounds()[2]

        def measured(path: Path) -> Image.Image:
            image = Image.open(path).convert("L")
            if band:
                factor = image.width / window_width
                image = image.crop((round(band[0] * factor), round(band[1] * factor),
                                    round((band[0] + band[2]) * factor), round((band[1] + band[3]) * factor)))
            return image

        images = [measured(f) for f in files]
        times = [float(f.stem) - sent[copy.kind] for f in files]
        rest = images[0]
        depth = [ImageStat.Stat(ImageChops.difference(image, rest)).mean[0] for image in images]
        deepest = max(depth) or 1e-6
        moved = next((t for t, d in zip(times, depth) if d > deepest * 0.05), None)
        if moved is None:
            result[f"{copy.kind}_problem"] = "the window did not change"
            continue
        curves[copy.kind] = [(t - moved, d / deepest) for t, d in zip(times, depth)]
        result[f"{copy.kind}_motion"] = {"frames": len(files), "moved_ms": round(moved, 1),
                                         "deepest": round(deepest / 255, 4),
                                         "back_ms": next((round(t - moved, 1) for t, d in zip(times, depth)
                                                          if t > moved + hold * 1000 and d < deepest * 0.05), None)}
        captures = sorted((held_dir / copy.kind).glob("*.png"), key=lambda f: float(f.stem))
        target = sent[copy.kind] + moved + held_at
        if captures:
            held = min(captures, key=lambda f: abs(float(f.stem) - target))
            result[f"{copy.kind}_held_ms"] = round(float(held.stem) - sent[copy.kind] - moved, 1)
            path = out / f"{name}.{copy.kind}.png"
            shutil.copyfile(held, path)
            shots[copy.kind] = path
    if curves:
        plot_curves(curves, out / f"{name}.curve.png", name)
        result["curve"] = f"{name}.curve.png"
    if len(bands) == len(copies) and len(shots) == len(copies):
        # The pressed element's band, at rest and held, in both copies, twice as large: the title's cut and the
        # controls with it.
        pieces = []
        for copy in copies:
            bx_, by_, bw, bh = bands[copy.kind]
            for state in ("rest", "held"):
                path = out / f"{name}.{copy.kind}.rest.png" if state == "rest" else shots[copy.kind]
                image = Image.open(path).convert("RGB")
                factor = image.width / copy.bounds()[2]
                box = (round((bx_ - 4) * factor), round((by_ - 4) * factor), round((bx_ + bw + 4) * factor),
                       round((by_ + bh + 4) * factor))
                piece = image.crop(box)
                pieces.append((f"{copy.kind} {state}", piece.resize((piece.width * 2, piece.height * 2), Image.NEAREST)))
        width = max(piece.width for _, piece in pieces) + 140
        sheet = Image.new("RGB", (width, sum(piece.height + 8 for _, piece in pieces)), (24, 24, 24))
        draw = ImageDraw.Draw(sheet)
        top = 0
        for label, piece in pieces:
            draw.text((8, top + piece.height // 2 - 6), label, fill=(235, 235, 235))
            sheet.paste(piece, (140, top))
            top += piece.height + 8
        sheet.save(out / f"{name}.band.png")
        result["band"] = f"{name}.band.png"
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


def windows_outside(copy: Copy, before: set, seconds: float) -> list[str]:
    """The copy's new windows on screen over `seconds` that lie outside its browser window, as a window of their own
    does: each once, with the moment it was seen (from the action) and its frame."""
    browser = copy.bounds()
    start = time.monotonic()
    seen: list[str] = []
    while time.monotonic() - start < seconds:
        for window in cua("list_windows", {"pid": copy.pid}).get("windows", []):
            if window["window_id"] in before or not window.get("is_on_screen") or window.get("layer") != 0:
                continue
            b = window["bounds"]
            x, y, width, height = b["x"], b["y"], b["width"], b["height"]
            inside = browser and browser[0] <= x and browser[1] <= y and x + width <= browser[0] + browser[2] \
                and y + height <= browser[1] + browser[3]
            if not inside and not any(entry.startswith(f"{window['window_id']} ") for entry in seen):
                seen.append(f"{window['window_id']} {window.get('title', '')!r} at {time.monotonic() - start:.2f} s: "
                            f"{x:.0f},{y:.0f} {width:.0f}x{height:.0f}")
        pause(0.03)
    return seen


def devtools_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """Input in each copy's docked Developer Tools over the engine's DevTools port (`parity/cdp.mjs`), as the
    person's clicks and wheel reach the tools' page: `devtools_cdp` is cdp.mjs's command and its numbers, in CSS
    pixels of the tools."""
    name = step["name"]
    result: dict = {"name": name}
    for copy in copies:
        answer = run(["node", str(HERE / "cdp.mjs"), str(copy.debugging_port()), "devtools://devtools",
                      *[str(part) for part in step["devtools_cdp"]]], check=False)
        if answer.returncode:
            result[f"{copy.kind}_problem"] = (answer.stderr or answer.stdout).strip()[:200]
    pause(step.get("settle", 1.0))
    settle_both(copies, out / f"{name}.settle", step)
    shots = {copy.kind: capture_step_window(step, copy, out / f"{name}.{copy.kind}.png") for copy in copies}
    result.update(compare(name, shots["gpui"], out))
    return result


def pointer_sequence_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """The real pointer plays `pointer_sequence` in each copy brought to the front, from an anchor point: `offset`
    points from the leading top corner of the element (`element`, `label`, `pick`), a negative x counted from its
    trailing edge, or `at` points from the window's top left. Actions: `["move", dx, dy]` (from the anchor, in 12
    steps, dragged while the button is down), `["down"]`, `["up"]`, `["scroll", lines]` (a mouse wheel's notches,
    positive up), `["wait", seconds]`, `["keys", key, …]` (a combo to the copy, its menu item's if it has one; `post` sends the keys anyway), `["capture", tag]` (the window, with `composite` its other windows over it).
    Each tag's pictures compare as `<name>-<tag>`; `differs` is the largest."""
    name = step["name"]
    result: dict = {"name": name}
    shots: dict[str, dict[str, Path]] = {}
    for copy in copies:
        window_x, window_y, _, _ = copy.bounds()
        if "at" in step:
            anchor = (window_x + step["at"][0], window_y + step["at"][1])
        else:
            elements = shown_first([e for e in copy.elements(step["element"])
                                    if e["label"].startswith(step.get("label", "")) and e["frame"]])
            if step.get("pick") in ("top", "bottom") and elements:
                elements = sorted(elements, key=lambda e: e["frame"][1])
                elements = elements[:1] if step["pick"] == "top" else elements[-1:]
            if not elements:
                result[f"{copy.kind}_problem"] = f"no element {step['element']}* labelled {step.get('label')!r}"
                continue
            x, y, width, height = elements[0]["frame"]
            ox, oy = step.get("offset", (width / 2, None))
            anchor = (x + (width + ox if ox < 0 else ox), y + (height / 2 if oy is None else oy))
        if not front_at(copy, anchor):
            result[f"{copy.kind}_problem"] = f"not in front at {anchor}"
        pause(0.3)
        prelude = ("import CoreGraphics; import Foundation\n"
                   "func post(_ t: CGEventType, _ x: Double, _ y: Double) { let e = CGEvent(mouseEventSource: nil, "
                   "mouseType: t, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left); "
                   "e?.post(tap: .cghidEventTap); usleep(16000) }\n"
                   "func wheel(_ lines: Int32, _ x: Double, _ y: Double) { let e = CGEvent(scrollWheelEvent2Source: "
                   "nil, units: .line, wheelCount: 1, wheel1: lines, wheel2: 0, wheel3: 0); e?.location = "
                   "CGPoint(x: x, y: y); e?.post(tap: .cghidEventTap); usleep(30000) }\n")
        # The pointer comes in from 40 points before the anchor, as a hand does: a still pointer's moves carry no
        # change, and a row takes the hover only from a move after its window became active.
        point = (anchor[0] - 40, anchor[1])
        script: list[str] = [f"post(.mouseMoved, {point[0]:.1f}, {point[1]:.1f})\nusleep(150000)\n"]
        pressed = False

        def flush() -> None:
            if script:
                run(["/usr/bin/swift", "-e", prelude + "".join(script)], check=False)
                note_own_input()
                script.clear()

        for action in step["pointer_sequence"]:
            kind = action[0]
            if kind == "move":
                target = (anchor[0] + action[1], anchor[1] + action[2])
                event = ".leftMouseDragged" if pressed else ".mouseMoved"
                for index in range(1, 13):
                    px = point[0] + (target[0] - point[0]) * index / 12
                    py = point[1] + (target[1] - point[1]) * index / 12
                    script.append(f"post({event}, {px:.1f}, {py:.1f})\n")
                point = target
            elif kind == "down":
                script.append(f"post(.leftMouseDown, {point[0]:.1f}, {point[1]:.1f})\n")
                pressed = True
            elif kind == "up":
                script.append(f"post(.leftMouseUp, {point[0]:.1f}, {point[1]:.1f})\n")
                pressed = False
            elif kind == "scroll":
                script.append(f"wheel({int(action[1])}, {point[0]:.1f}, {point[1]:.1f})\n")
            elif kind == "wait":
                flush()
                pause(action[1])
            elif kind in ("keys", "post"):
                flush()
                copy.keys(action[1:], post=kind == "post")
            elif kind == "capture":
                flush()
                path = out / f"{name}-{action[1]}.{copy.kind}.png"
                shots.setdefault(action[1], {})[copy.kind] = capture_step_window(step, copy, path)
        if pressed:
            script.append(f"post(.leftMouseUp, {point[0]:.1f}, {point[1]:.1f})\n")
        flush()
        pause(0.3)
        move_pointer(window_x + WINDOW_FRAME[2] + 100, window_y + 400)
        pause(step.get("between", 0.5))
    worst = 0.0
    for tag, pair in shots.items():
        if len(pair) == len(copies):
            compared = compare(f"{name}-{tag}", pair["gpui"], out)
            result.setdefault("captures", {})[tag] = compared
            if compared.get("unreferenced"):
                result["unreferenced"] = True
            result[f"{tag}_differs"] = compared["differs"]
            worst = max(worst, compared["differs"])
    result["differs"] = worst if shots else 1.0
    return result


def archive_sheet(copy: Copy, path: Path, expected: bool | None) -> str | None:
    """Capture the sheet or the Archive it leaves open. None checks that only the browser remains."""
    windows = [w for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])
               if w.get("is_on_screen") and w.get("title") != "OpenArc Engine Host"]
    if not any(w["window_id"] == copy.window for w in windows):
        return "browser window missing"
    archives = [w for w in windows if w["window_id"] != copy.window and (w.get("title") or "").startswith("Archive — ")]
    if len(archives) != int(expected is not None):
        return f"expected {int(expected is not None)} archive windows, found {len(archives)}"
    panels = [w for w in windows if w["window_id"] != copy.window and not w.get("title")
              and w["bounds"]["width"] > 120 and w["bounds"]["height"] > 60]
    if len(panels) != int(bool(expected)):
        return f"expected {int(bool(expected))} archive confirmations, found {len(panels)}"
    if expected is None:
        return None
    parent = archives[0]
    if not expected:
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{parent['window_id']}", str(path)])
        return None
    panel = panels[0]
    # The AppKit sheet's AX children are in the Archive window's accessibility tree.
    tree = cua("get_window_state", {"pid": copy.pid, "window_id": (panel if copy.gpui else parent)["window_id"],
                                    "max_elements": 500}).get("tree_markdown", "")
    for title in ("Clear Archive", "Cancel"):
        if f'AXButton "{title}"' not in tree:
            return f"archive confirmation missing {title}"
    run(["/usr/sbin/screencapture", "-x", "-o", f"-l{panel['window_id']}", str(path)])
    with Image.open(path) as image:
        b, p = panel["bounds"], parent["bounds"]
        # A sheet capture may also include its parent. Identify that case by the aspect ratio.
        if abs(image.width * b["height"] - image.height * b["width"]) > max(b["width"], b["height"]):
            scale = image.width / p["width"]
            x, y = b["x"] - p["x"], b["y"] - p["y"]
            image.crop(tuple(round(v * scale) for v in (x, y, x + b["width"], y + b["height"]))).save(path)
    return None


def play_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    if "expected_link" in step:
        # Check each copy against the fixture. Both could copy the same wrong tab.
        for copy in copies:
            run([str(BIN / "pasteboard"), "clear", copy.pasteboard()])
        result = peek_step(step, copies, out) if "peek" in step else windows_step(step, copies, out)
        for copy in copies:
            link = wait_until(copy.pasteboard_text, 2, 0.2) or ""
            result[f"{copy.kind}_link"] = link
            if link != step["expected_link"]:
                result[f"{copy.kind}_problem"] = f"expected {step['expected_link']!r}, copied {link!r}"
                result["differs"] = 1.0
        return result
    if "press_hold" in step:
        return press_hold_step(step, copies, out)
    if "pointer_sequence" in step:
        return pointer_sequence_step(step, copies, out)
    if "devtools_cdp" in step:
        return devtools_step(step, copies, out)
    if "hover" in step:
        frame = hover_frame(step, copies)
        if frame is None:
            return {"name": name, "differs": 1.0, "gpui_problem": f"no element {step['hover']}*"}
        shots = {}
        for copy in copies:
            # After the welcome started the copies again their windows may lie apart: each finds its own element.
            if step.get("own_frame"):
                frame = hover_frame(step, (copy,)) or frame
            problem = hover_capture(step, copy, frame, out / f"{name}.{copy.kind}.png")
            if problem:
                result[f"{copy.kind}_problem"] = problem
            shots[copy.kind] = out / f"{name}.{copy.kind}.png"
        if all(path.exists() for path in shots.values()):
            result.update(compare(name, shots["gpui"], out))
        else:
            result["differs"] = 1.0
        return result
    if "window_move" in step:
        return window_move_step(step, copies)
    if "click" in step:
        # The real pointer clicks an element with modifier keys held (`modifiers`: cmd, shift), in each copy brought
        # to the front, as a person picks rows together.
        # `at`: a place in the window instead, for what has no element (a page's link).
        place = {key: step[key] for key in ("at",) if key in step}
        frame = hover_frame({"hover": step["click"], "label": step.get("label", ""), **place}, copies)
        if frame is None:
            return {"name": name, "differs": 1.0, "gpui_problem": f"no element {step['click']}*"}
        x, y, width, height = frame
        flags = " | ".join({"cmd": ".maskCommand", "shift": ".maskShift"}[key] for key in step.get("modifiers", []))
        keys = {"cmd": 55, "shift": 56}
        for copy in copies:
            run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
                 f"{copy.pid})?.activate(options: [])"], check=False)
            pause(0.8)
            # The keys go down before the press and up after the release, so none is left held.
            script = ("import CoreGraphics; import Foundation\n"
                      f"let p = CGPoint(x: {x + width / 2}, y: {y + height / 2})\n"
                      f"let flags: CGEventFlags = [{flags}]\n"
                      "func key(_ code: UInt16, _ down: Bool) { let e = CGEvent(keyboardEventSource: nil, virtualKey: "
                      "code, keyDown: down); e?.type = .flagsChanged; e?.flags = down ? flags : []; "
                      "e?.post(tap: .cghidEventTap); usleep(30000) }\n"
                      "func post(_ t: CGEventType) { let e = CGEvent(mouseEventSource: nil, mouseType: t, "
                      "mouseCursorPosition: p, mouseButton: .left); e?.flags = t == .mouseMoved ? [] : flags; "
                      "e?.post(tap: .cghidEventTap); usleep(40000) }\n"
                      "post(.mouseMoved); usleep(200000)\n")
            codes = [keys[key] for key in step.get("modifiers", [])]
            script += "".join(f"key({code}, true)\n" for code in codes)
            script += "post(.leftMouseDown); post(.leftMouseUp)\n"
            script += "".join(f"key({code}, false)\n" for code in reversed(codes))
            run(["/usr/bin/swift", "-e", script], check=False)
            note_own_input()
            pause(0.3)
            move_pointer(x + 900, y + 300)
        pause(step.get("settle", 1.0))
        settle_both(copies, out / f"{name}.settle")
        shots = {copy.kind: capture_step_window(step, copy, out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        return result
    if "nav_click" in step:
        # A middle click on the button in each copy, in the background.
        button = step["nav_click"]
        for copy in copies:
            target = next((e for e in copy.elements(f"browser.site.{button}") if e.get("frame")), None)
            window = next((w for w in browser_windows(copy) if w["window_id"] == copy.window), None)
            if not target or not window:
                result[f"{copy.kind}_problem"] = f"no button browser.site.{button} in the browser window"
                continue
            x, y, width, height = target["frame"]
            ox, oy, _, _ = copy.bounds()
            click_in_window(copy, window, x - ox + width / 2, y - oy + height / 2, button="middle")
        pause(step.get("settle", 1.5))
        settle_both(copies, out / f"{name}.settle", step)
        shots = {copy.kind: capture_step_window(step, copy, out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        return result
    if "drag_url" in step:
        # A web address dragged in from another app (`parity/dragsource.swift`): its window shows at `from` in the
        # copy's window (points from its top left), the real pointer carries the address to `to` and lets go there.
        for copy in copies:
            x, y, _, _ = copy.bounds()
            fx, fy = step["from"]
            tx, ty = step.get("to", (0, 0))
            if "to_element" in step:
                # `to_element` (with `label`): let go on that row's top edge, where a drop goes before it.
                rows = [e for e in copy.elements(step["to_element"]) if e["label"].startswith(step.get("label", ""))
                        and e["frame"]]
                if not rows:
                    result[f"{copy.kind}_problem"] = f"no element {step['to_element']}* labelled {step.get('label')!r}"
                    continue
                ex, ey, _, _ = rows[0]["frame"]
                tx, ty = ex + 40 - x, ey + 3 - y
            if not front_at(copy, (x + tx, y + ty)):
                result[f"{copy.kind}_problem"] = "not in front at the drop"
            answer = run([str(BIN / "dragsource"), step["drag_url"], str(x + fx), str(y + fy), str(x + tx),
                          str(y + ty)], check=False, timeout=30).stdout.strip()
            note_own_input()
            result[f"{copy.kind}_drop"] = answer
            move_pointer(x + 900, y + 300)
        pause(step.get("settle", 1.5))
        shots = {copy.kind: capture_step_window(step, copy, out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        return result
    if "drag" in step:
        # The real pointer presses an element, carries it `by` points and lets go, in each copy brought to the front.
        # `at` places the press in the window, in points from its top left, for what lists no element.
        hover = {"hover": step["drag"], "label": step.get("label", "")}
        for key in ("at", "pick"):
            if key in step:
                hover[key] = step[key]
        frame = hover_frame(hover, copies)
        if frame is None:
            return {"name": name, "differs": 1.0, "gpui_problem": f"no element {step['drag']}*"}
        x, y, width, height = frame
        start = (x + width / 2, y + min(height / 2, 60))
        if step.get("into_folder"):
            folder = hover_frame({"hover": "browser.sidebar.folder."}, copies)
            if not folder:
                return {"name": name, "differs": 1.0, "gpui_problem": "no folder for the drop"}
            fx, fy, fw, fh = folder
            bx, by = fx + fw / 2 - start[0], fy + fh / 2 - start[1]
        else:
            bx, by = step["by"]
        released: dict = {}
        landing_dir = out / "frames" / f"{name}-release"
        shutil.rmtree(landing_dir, ignore_errors=True)
        for copy in copies:
            # Active, and its window the topmost at the press: a press on an inactive AppKit window only brings it
            # forward (no first mouse), so the card stayed put while GPUI's, which takes the first mouse, moved.
            if not front_at(copy, start):
                result[f"{copy.kind}_problem"] = f"not in front at {start}"
            pause(0.3)
            # `alt`: Option held through the drag, as a copying drag holds it.
            flags = ".maskAlternate" if step.get("alt") else "[]"
            prelude = ("import CoreGraphics; import Foundation\n"
                       f"let s = CGPoint(x: {start[0]}, y: {start[1]})\n"
                       "func post(_ t: CGEventType, _ p: CGPoint) { let e = CGEvent(mouseEventSource: nil, "
                       f"mouseType: t, mouseCursorPosition: p, mouseButton: .left); e?.flags = {flags}; "
                       "e?.post(tap: .cghidEventTap); usleep(16000) }\n")
            # `slow`: a pause after the press and 60 steps, for drags AppKit starts as a dragging session.
            steps = 60 if step.get("slow") else 20
            # `rest_at`: the pointer rests there first (points in the window), as on the edge that brings the hidden
            # sidebar out, then goes to the press.
            rest = ""
            if "rest_at" in step:
                rx, ry = WINDOW_FRAME[0] + step["rest_at"][0], WINDOW_FRAME[1] + step["rest_at"][1]
                rest = f"post(.mouseMoved, CGPoint(x: {rx}, y: {ry})); usleep(700000)\n"
                rest += "for i in 1...10 { post(.mouseMoved, CGPoint(x: " + f"{rx} + (s.x - {rx}) * Double(i) / 10, "
                rest += f"y: {ry} + (s.y - {ry}) * Double(i) / 10)) }}\n"
            carry = (rest + "post(.mouseMoved, s); post(.leftMouseDown, s)\n"
                     + ("usleep(300000)\n" if step.get("slow") else ""))
            if "via" in step:
                # `via`: the pointer passes there first (points from the press) and rests a moment, then goes on.
                vx, vy = step["via"]
                carry += (f"for i in 1...{steps} {{ post(.leftMouseDragged, CGPoint(x: s.x + {vx} * Double(i) / "
                          f"{steps}, y: s.y + {vy} * Double(i) / {steps})) }}\nusleep(600000)\n")
                carry += (f"for i in 1...{steps} {{ post(.leftMouseDragged, CGPoint(x: s.x + {vx} + ({bx} - {vx}) * "
                          f"Double(i) / {steps}, y: s.y + {vy} + ({by} - {vy}) * Double(i) / {steps})) }}\n")
            else:
                carry += (f"for i in 1...{steps} {{ post(.leftMouseDragged, CGPoint(x: s.x + {bx} * Double(i) / "
                          f"{steps}, y: s.y + {by} * Double(i) / {steps})) }}\n")
            release = f"post(.leftMouseUp, CGPoint(x: s.x + {bx}, y: s.y + {by}))\n"
            if step.get("alt"):
                # Option goes down before the press and up after the release, so it is not left held.
                option = ("func option(_ down: Bool) { let e = CGEvent(keyboardEventSource: nil, virtualKey: 58, "
                          "keyDown: down); e?.type = .flagsChanged; e?.flags = down ? .maskAlternate : []; "
                          "e?.post(tap: .cghidEventTap); usleep(30000) }\n")
                prelude += option
                carry = "option(true)\n" + carry
                release += "option(false)\n"
            if step.get("hold"):
                # `hold`: the copy is captured with the element still held over the place, then let go.
                run(["/usr/bin/swift", "-e", prelude + carry], check=False)
                # `hold_for`: how long it rests there first, for what waits on a resting drag.
                pause(step.get("hold_for", 0.6))
                copy.capture(out / f"{name}.{copy.kind}.png")
                # `record_release`: the window recorded as the element is let go, for the drop's landing.
                recorder = None
                if step.get("record_release"):
                    recorder = start_recorder(step["record_release"] + 0.3, landing_dir, copy)
                released[copy.kind] = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
                run(["/usr/bin/swift", "-e", prelude + release], check=False)
                if recorder:
                    recorder.wait(timeout=step["record_release"] + 60)
            else:
                run(["/usr/bin/swift", "-e", prelude + carry + release], check=False)
            note_own_input()
            pause(0.3)
            move_pointer(x + 900, y + 300)
        pause(step.get("settle", 1.0))
        if step.get("into_folder"):
            # A lit folder during the drag is not proof that mouse-up reached the list.
            for copy in copies:
                pinned = json.loads(copy.control("state"))["pinned"]
                if not any(row.endswith(" (open)") and tab == step["label"] for row, tab in zip(pinned, pinned[1:])):
                    result[f"{copy.kind}_problem"] = f"tab missing below the open folder after drop: {pinned}"
        if step.get("record_release") and len(released) == len(copies):
            result["motion"] = analyse_motion(f"{name}-release", landing_dir, copies, released, out,
                                              crop=step.get("motion_crop"))
        if step.get("hold"):
            shots = {copy.kind: out / f"{name}.{copy.kind}.png" for copy in copies}
        else:
            shots = {copy.kind: capture_step_window(step, copy, out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        return result
    if "record_popup" in step:
        return record_popup_step(step, copies, out)
    if step.get("swap_profiles"):
        relaunch_with_defaults(step, copies)
        settle_both(copies, out / f"{name}.relaunch")
    if "menubar_press" in step:
        # An app menu item pressed over accessibility, in the background, and the popover it opens.
        for copy in copies:
            before = {window["window_id"] for window in cua("list_windows", {"pid": copy.pid}).get("windows", [])}
            if "pasteboard" in step:
                # Text on the copy's own pasteboard for the item to paste, never the person's clipboard.
                run([str(BIN / "pasteboard"), "write", copy.pasteboard(), step["pasteboard"]])
            if copy.gpui and "gpui_action" in step:
                # GPUI enables a menu item only for its active window; a background copy takes the action itself.
                answer = copy.control(f"action {step['gpui_action']}")
                if answer != "ok":
                    result[f"{copy.kind}_problem"] = answer
            elif run([str(BIN / "ax"), "menubarpress", str(copy.pid), step["menubar_press"]], check=False).returncode:
                result[f"{copy.kind}_problem"] = f"no menu item {step['menubar_press']!r}"
            if step.get("watch_windows"):
                separate = windows_outside(copy, before, step["watch_windows"])
                result[f"{copy.kind}_windows_outside"] = separate
                if separate:
                    result[f"{copy.kind}_problem"] = f"a window of its own showed: {separate[0]}"
        pause(step.get("settle", 1.0))
        if step.get("capture") == "window":
            # The item changes the window, not a popover.
            if identifier := step.get("expect_control"):
                for copy in copies:
                    if not wait_until(lambda: copy.elements(identifier), 5, 0.3):
                        result[f"{copy.kind}_problem"] = f"no control {identifier}"
            settle_both(copies, out / f"{name}.settle", step)
            shots = {copy.kind: capture_step_window(step, copy, out / f"{name}.{copy.kind}.png") for copy in copies}
            result.update(compare(name, shots["gpui"], out))
            return result
        if "press_label" in step:
            # A control in the popover, by its label: AppKit names the editor's controls no other way.
            for copy in copies:
                # GPUI builds a new window's accessibility tree once a client asks for it.
                pressed = wait_until(lambda: run([str(BIN / "ax"), "presslabel", str(copy.pid), step["press_label"]],
                                                 check=False).returncode == 0, 5, 0.5)
                note_own_input()
                if not pressed:
                    result[f"{copy.kind}_problem"] = f"no button {step['press_label']!r}"
            pause(step.get("after_press", 1.0))
            result.update(capture_popups(name, copies, out))
            # What the window shows once the popover is gone, the theme applied.
            pause(1.0)
            shots = {copy.kind: copy.capture(out / f"{name}-window.{copy.kind}.png") for copy in copies}
            result["window"] = compare(f"{name}-window", shots["gpui"], out)
            return result
        result.update(capture_popups(name, copies, out, step.get("popup_inset", MARGIN_OF_POPOVERS),
                                     not step.get("keep_open"), step.get("popup_arrow", 0)))
        return result
    if step.get("menubar"):
        if version := step.get("system_version"):
            relaunch_with_defaults({"relaunch_defaults": {}, "relaunch_env": {"OPENARC_SYSTEM_VERSION": version}}, copies)
            pause(2)
        # The app menus, item by item with their shortcuts, read over accessibility: no focus, no pointer.
        menus = {copy.kind: run([str(BIN / "ax"), "menubar", str(copy.pid)], check=False).stdout.splitlines()
                 for copy in copies}
        gpui = menus["gpui"]
        if version:
            titles = ("Add Add-on to WebKit Pages", "Add-ons in WebKit Pages")
            found = [title for title in titles if any(title in item for item in gpui)]
            expected = list(titles) if version == "15.4" else []
            result.update(version_override=version, addons=found, differs=float(found != expected))
            if not any(item.startswith("View >") for item in gpui) or found != expected:
                result["menu_problem"] = f"expected View with {expected}, got {found}"
            return result
        stored = reference(name, "menu", gpui)
        result["menu_missing"] = [item for item in stored if item not in gpui]
        result["menu_extra"] = [item for item in gpui if item not in stored]
        result["differs"] = round((len(result["menu_missing"]) + len(result["menu_extra"])) / max(len(stored), 1), 4)
        if step.get("window_items"):
            # The windows the Window menu lists, in its order.
            listed = {kind: [item for item in items if item.startswith("Window >")] for kind, items in menus.items()}
            result["window_items"] = listed
            if reference(name, "window-items", listed["gpui"]) != plain(listed["gpui"]):
                result["differs"] = 1.0
        return result
    if "menu" in step:
        place = {"at": step["at"]} if "at" in step else {}
        frame = hover_frame({"hover": step["menu"], "label": step.get("label", ""), **place}, copies)
        if FRONT_ALLOWED and step.get("popup") and "choose" in step:
            # In front, each copy is the active app as a person's is: its menu's item opens the popover with the
            # keyboard in it, which is captured before the other copy comes forward.
            menus, popups, placed = {}, {}, {}
            for copy in copies:
                bring_to_front(copy)
                menus[copy.kind] = menu_items(step, copy, frame)
                pause(step.get("settle", 1.0))
                popups[copy.kind] = capture_popups(name, (copy,), out, gpui_arrow=step.get("popup_arrow", 0),
                                                   screen=True)
                placed.update(popups[copy.kind].get("popup", {}))
            send_to_back()
            result["menu"] = menus
            gpui = menus["gpui"]
            if isinstance(gpui, str):
                result["gpui_problem"] = gpui
                result["differs"] = 1.0
                return result
            stored = reference(name, "menu", gpui)
            if isinstance(stored, list):
                odd = [item for item in stored if item not in gpui] + [item for item in gpui if item not in stored]
                result["menu_differs"] = round(len(odd) / max(len(stored), 1), 4)
            result["popup"] = placed
            for kind in popups:
                result.update({key: value for key, value in popups[kind].items() if key.endswith("_problem")})
            if (out / f"{name}.gpui.png").exists() and len(placed) == len(copies):
                result.update(compare(name, out / f"{name}.gpui.png", out))
            else:
                result["differs"] = 1.0
            return result
        menus = {copy.kind: menu_items(step, copy, frame) for copy in copies}
        result["menu"] = menus
        gpui = menus["gpui"]
        if isinstance(gpui, str):
            # A screenshot of the unchanged window must not mask a failed menu command.
            result["gpui_problem"] = gpui
            result["differs"] = 1.0
            return result
        stored = reference(name, "menu", gpui)
        if isinstance(stored, list):
            missing = [item for item in stored if item not in gpui]
            extra = [item for item in gpui if item not in stored]
            result["menu_missing"], result["menu_extra"] = missing, extra
            result["differs"] = round((len(missing) + len(extra)) / max(len(stored), 1), 4)
        else:
            result["differs"] = 1.0
        if "choose" not in step:
            return result
        # What the item did, as both windows show it.
        pause(step.get("settle", 1.0))
        if step.get("popup"):
            menu_differs = result["differs"]
            result.update(capture_popups(name, copies, out, gpui_arrow=step.get("popup_arrow", 0)))
            result["menu_differs"] = menu_differs
            return result
        shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
        menu_differs = result["differs"]
        result.update(compare(name, shots["gpui"], out))
        result["menu_differs"] = menu_differs
        return result
    if "open_link" in step:
        return open_link_step(step, copies, out)
    if "settings" in step:
        return settings_step(step, copies, out)
    if step.get("about"):
        return about_step(step, copies, out)
    if "onboarding" in step:
        return onboarding_step(step, copies, out)
    if "tray_remove" in step:
        return tray_remove_step(step, copies, out)
    if "download_open" in step or "download_viewer_close" in step or "download_space" in step:
        return download_open_step(step, copies, out)
    if "tray_tooltip" in step:
        return tray_tooltip_step(step, copies, out)
    if "windows" in step:
        return windows_step(step, copies, out)
    if step.get("relaunch_frames"):
        return relaunch_frames_step(step, copies, out)
    if step.get("whats_new"):
        return whats_new_step(step, copies, out)
    if "whats_new_open" in step:
        return whats_new_open_step(step, copies, out)
    if "relaunch_defaults" in step:
        relaunch_with_defaults(step, copies)
    if "web_app" in step:
        return web_app_step(step, copies, out)
    if step.get("account"):
        return account_step(step, copies, out)
    if step.get("sync"):
        return sync_step(step, copies, out)
    if step.get("share"):
        return share_step(step, copies, out)
    if "plugin" in step:
        return plugin_step(step, copies, out)
    if "agent" in step:
        return agent_step(step, copies, out)
    if "journey" in step:
        return journey_step(step, copies, out)
    if "today_groups" in step:
        return today_groups_step(step, copies, out)
    if "max" in step:
        return max_step(step, copies, out)
    if "pip" in step:
        return pip_step(step, copies, out)
    if "peek" in step:
        return peek_step(step, copies, out)
    if step.get("popup") and ("press" in step or "press_label_only" in step):
        # A press that opens a panel of its own, as the + over the dock does.
        for copy in copies:
            problem = act(step, copy)
            if problem:
                result[f"{copy.kind}_problem"] = problem
        pause(step.get("settle", 1.0))
        result.update(capture_popups(name, copies, out, step.get("popup_inset", MARGIN_OF_POPOVERS),
                                     not step.get("keep_open")))
        if step.get("window"):
            # What the press did to the page beside the panel.
            settle_both(copies, out / f"{name}.settle")
            shots = {copy.kind: copy.capture(out / f"{name}-window.{copy.kind}.png") for copy in copies}
            result["window"] = compare(f"{name}-window", shots["gpui"], out)
        return result
    if "record" in step and FRONT_CURVES:
        # Each copy in front in turn, its window recorded alone: a window in front, active and uncovered, is paced
        # frame for frame, as a person sees it. Both are captured inactive after, behind Finder.
        frames_dir = out / "frames" / name
        shutil.rmtree(frames_dir, ignore_errors=True)
        sent = {}
        for copy in copies:
            bring_to_front(copy)
            recorder = start_recorder(step["record"] + 0.3, frames_dir, copy)
            if not recorder:
                raise RuntimeError("the frame recorder did not start")
            problem = act(step, copy, sent)
            if problem:
                result[f"{copy.kind}_problem"] = problem
            recorder.wait(timeout=step["record"] + 60)
        send_to_back()
        result["motion"] = analyse_motion(name, frames_dir, copies, sent, out, step.get("edge_y"))
        result["motion"]["front"] = True
        result["sent_ms"] = sent
        pause(0.3)
    elif "record" in step:
        frames_dir = out / "frames" / name
        shutil.rmtree(frames_dir, ignore_errors=True)
        recorded = [button_region(copy, step["turns"]) for copy in copies] if "turns" in step else copies
        recorder = start_recorder(step["record"] + 0.3, frames_dir, *recorded)
        if not recorder:
            raise RuntimeError("the frame recorder did not start")
        sent: dict = {}
        for copy in copies:
            problem = act(step, copy, sent)
            if problem:
                result[f"{copy.kind}_problem"] = problem
        recorder.wait(timeout=step["record"] + 60)
        result["motion"] = analyse_motion(name, frames_dir, copies, sent, out, step.get("edge_y"))
        result["sent_ms"] = sent
        if "turns" in step:
            for copy in copies:
                frames = turning_frames(frames_dir / str(copy.window))
                result["turning_frames"] = frames
                if frames < 3:
                    result[f"{copy.kind}_problem"] = f"the glyph changed at once: {frames} frames between its ends"
        pause(0.3)
    else:
        for copy in copies:
            problem = act(step, copy)
            if problem:
                result[f"{copy.kind}_problem"] = problem
        pause(step.get("settle", 1.0))
        settle_both(copies, out / f"{name}.settle")
    shots = {}
    for copy in copies:
        if "expect_draft" in step:
            # AXValue on the enclosing GPUI field can be nil even with visible text. Inspect the
            # resulting draft and selected Space after real typing, Escape or the Create button.
            state = json.loads(copy.control("state"))
            expected = step["type"] if step["expect_draft"] else None
            if "space_draft" not in state or state["space_draft"] != expected:
                result[f"{copy.kind}_problem"] = f"expected Space draft {expected!r}, got {state.get('space_draft')!r}"
            if "expect_space" in step and state["space"] != step["expect_space"]:
                result[f"{copy.kind}_problem"] = f"Create Space left {state['space']!r} selected"
        path = out / f"{name}.{copy.kind}.png"
        if "archive_sheet" in step or step.get("archive_closed"):
            problem = archive_sheet(copy, path, step.get("archive_sheet"))
            if problem:
                result[f"{copy.kind}_sheet_problem"] = problem
            elif "archive_sheet" in step:
                shots[copy.kind] = path
                continue
        shots[copy.kind] = capture_step_window(step, copy, path)
    result.update(compare(name, shots["gpui"], out))
    if filename := step.get("download_file"):
        for copy in copies:
            path = copy.downloads() / filename
            if not path.is_file() or path.read_bytes() != b"OpenArc direct download test\n":
                result[f"{copy.kind}_download_problem"] = f"missing or incomplete {filename}"
            elif not copy.elements("browser.split.pane-bar.grip."):
                result[f"{copy.kind}_tab_problem"] = "the previous split is no longer visible"
    if "ids" in step:
        # `ids`: the accessibility identifiers under this prefix in each copy, as both name them.
        def identifiers(copy: Copy) -> list[str]:
            lines = run([str(BIN / "ax"), "list", str(copy.pid), step["ids"]], check=False).stdout.splitlines()
            return sorted({json.loads(line)["id"] for line in lines if line.startswith("{")})
        listed = {copy.kind: identifiers(copy) for copy in copies}
        result["ids"] = listed
        stored = reference(step["name"], "ids", listed["gpui"])
        result["ids_missing"] = [line for line in stored if line not in listed["gpui"]]
        result["ids_new"] = [line for line in listed["gpui"] if line not in stored]
    return result


def button_region(copy: Copy, button: str) -> str:
    """The button's part of the screen for the recorder, at two pixels a point: its glyph is a few points wide."""
    left, top, _, _ = copy.bounds()
    x, y, width, height = map(float, copy.control(f"anchor {button}").split()[:4])
    return f"app:{copy.pid}:{copy.window}:{left + x},{top + y},{width},{height},2"


def turning_frames(directory: Path) -> int:
    """How many recorded frames show the button's glyph on its way: like neither the first frame nor the last."""
    glyphs = []
    for file in sorted(directory.glob("*.png"), key=lambda file: float(file.stem)):
        with Image.open(file) as image:
            glyphs.append(image.convert("L"))
    differs = lambda one, other: ImageStat.Stat(ImageChops.difference(one, other)).mean[0] > 0.5
    if len(glyphs) < 2 or not differs(glyphs[0], glyphs[-1]):
        return 0
    return sum(differs(glyph, glyphs[0]) and differs(glyph, glyphs[-1]) for glyph in glyphs)


def record_popup_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """Records each copy's window region with every window of the copy in it, the popover the step opens or closes
    included, from the step's menu item (or GPUI action) or keys on: the popover's own open or close curve."""
    name = step["name"]
    result: dict = {"name": name}
    frames_dir = out / "frames" / name
    shutil.rmtree(frames_dir, ignore_errors=True)
    regions = []
    for copy in copies:
        x, y, width, height = copy.bounds()
        regions.append(f"app:{copy.pid}:{copy.window}:{x},{y},{width},{height}")
    recorder = start_recorder(step["record_popup"] + 0.3, frames_dir, *regions)
    if not recorder:
        raise RuntimeError("the frame recorder did not start")
    sent: dict = {}
    for copy in copies:
        sent[copy.kind] = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        if "keys" in step:
            sent[copy.kind] = copy.keys(step["keys"])
        elif "press" in step:
            if not copy.press(step["press"]):
                result[f"{copy.kind}_problem"] = f"no control {step['press']}"
        elif copy.gpui and "gpui_action" in step:
            answer = copy.control(f"action {step['gpui_action']}")
            if answer != "ok":
                result[f"{copy.kind}_problem"] = answer
        elif run([str(BIN / "ax"), "menubarpress", str(copy.pid), step["menubar_press"]], check=False).returncode:
            result[f"{copy.kind}_problem"] = f"no menu item {step['menubar_press']!r}"
    recorder.wait(timeout=step["record_popup"] + 60)
    result["motion"] = analyse_motion(name, frames_dir, copies, sent, out)
    result["sent_ms"] = sent
    result["differs"] = 0.0
    pause(0.5)
    return result


# MARK: - Several windows

# The steps with a second window: File ▸ New Window opens it beside the first, a row picked there brings that tab's
# page over, and its close button closes it. `windows` names what a step does; the newest window is captured.
WINDOW_STEPS: list[dict] = [
    {"name": "new-window", "seeded_profile": True, "windows": "new", "settle": 1.5},
    {"name": "new-window-bar-closed", "windows": "keys", "keys": ["escape"], "settle": 1.0},
    {"name": "new-window-tab", "windows": "click", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 2.0},
    {"name": "new-window-closed", "windows": "close", "settle": 1.5},
    # File ▸ New Small Window, a page typed into the bar it asks with first, then Open in, which makes the small
    # window's page a tab of the window.
    {"name": "small-window", "windows": "small", "url": "openarc-parity.localhost:47731/green.html", "settle": 2.5},
    {"name": "small-window-opened-in", "windows": "press", "press": "browser.peek.open-in", "settle": 2.0},
    # Open in's chevron: the Space picker over the bar's trailing end; Work chosen takes the page there as a tab.
    {"name": "small-window-spaces", "windows": "small", "url": "openarc-parity.localhost:47731/orange.html",
     "settle": 2.5},
    # Zoom and find in the small window's page, as in a tab.
    {"name": "small-window-zoomed", "windows": "keys", "keys": ["cmd", "="], "post_gpui": True, "settle": 1.0},
    {"name": "small-window-find", "windows": "keys", "keys": ["cmd", "f"], "settle": 1.0},
    {"name": "small-window-find-typed", "windows": "keys", "type": "orange", "keys": ["return"], "settle": 1.0},
    {"name": "small-window-find-closed", "windows": "keys", "keys": ["escape"], "settle": 1.0},
    {"name": "small-window-zoom-reset", "windows": "keys", "keys": ["cmd", "0"], "post_gpui": True, "settle": 5.5},
    # With each copy in front, as a person zooms and finds there.
    {"name": "small-window-front-zoomed", "windows": "keys", "keys": ["cmd", "="], "front": True, "settle": 1.0,
     "pointer": True},
    {"name": "small-window-front-find", "windows": "keys", "keys": ["cmd", "f"], "post_gpui": True, "front": True, "settle": 1.0,
     "pointer": True},
    {"name": "small-window-front-done", "windows": "keys", "keys": ["escape"], "settle": 0.5, "pointer": True},
    {"name": "small-window-front-reset", "windows": "keys", "keys": ["cmd", "0"], "front": True, "settle": 5.5,
     "pointer": True},
    {"name": "small-window-space-picker", "windows": "click_at", "from_right": [22, 24], "settle": 1.0},
    {"name": "small-window-opened-in-space", "windows": "keys", "type": "Work", "keys": ["return"], "settle": 2.0},
    # File ▸ New Incognito Window: a slate window without Spaces asking where to go; a page there; its close.
    {"name": "incognito-window", "windows": "new", "menu_path": "File > New Incognito Window",
     "gpui_action": "openarc::NewIncognitoWindow", "settle": 1.5},
    {"name": "incognito-page", "windows": "keys", "type": "openarc-parity.localhost:47731/violet.html",
     "keys": ["return"], "settle": 2.5},
    {"name": "incognito-closed", "windows": "close", "settle": 1.5},
]
SCENARIO.extend(WINDOW_STEPS)

# File ▸ New Window with only an incognito window open: the profile's first window opens again on its saved session,
# where the closed one was left (its kept frame). The incognito window closes after, leaving that one.
LONE_INCOGNITO_STEPS: list[dict] = [
    {"name": "lone-incognito-window", "windows": "new", "menu_path": "File > New Incognito Window",
     "gpui_action": "openarc::NewIncognitoWindow", "settle": 1.5},
    {"name": "lone-incognito-first-closed", "windows": "close", "oldest": True, "settle": 1.5},
    {"name": "lone-incognito-new-window", "windows": "new", "settle": 2.5},
    {"name": "lone-incognito-closed", "windows": "close", "oldest": True, "settle": 1.5},
    # Both copies again from launch: the first window opens at the frame each kept, under the same key; without
    # one, centered at 1360 x 860.
    {"name": "first-window-frame-restored", "relaunch_frames": True},
    {"name": "first-window-frame-centered", "relaunch_frames": True, "forget": True},
    # Settings' blurred background, the Mac app's default: what lies behind the window shows through its blur where
    # nothing covers it (the run's own display behind both), then the solid background again for the steps after.
    {"name": "window-blurred", "relaunch_defaults": {"browser.settings.blurredChromeBackgroundEnabled": True},
     "settle": 2.5},
    # Over the blur the page's corners show the blurred background around them, and the hidden sidebar brought out
    # over the page (Reveal Tab in Sidebar) takes the window's material under it, then is pinned again.
    {"name": "window-blurred-hidden", "keys": ["cmd", "s"], "settle": 1.0},
    {"name": "window-blurred-floating", "menubar_press": "Tabs > Reveal Tab in Sidebar",
     "gpui_action": "openarc::RevealCurrentTab", "capture": "window", "settle": 1.0},
    {"name": "window-blurred-pinned", "keys": ["cmd", "s"], "settle": 1.0},
    {"name": "window-solid", "relaunch_defaults": {"browser.settings.blurredChromeBackgroundEnabled": False},
     "settle": 2.5},
]
SCENARIO.extend(LONE_INCOGNITO_STEPS)

# Over the page, what the engine leaves to the interface: a page whose renderer ends (killed, as a crash ends it)
# shows the crash page ("Tab crashed. Maybe reload the page?" and the error code) until Reload loads it again; a page
# that asks for HTTP sign-in shows the engine's sign-in prompt over it, which the right name and password pass. Back
# leaves each page.
OVER_PAGE_STEPS: list[dict] = [
    {"name": "sad-tab-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "sad-tab-page", "type": "openarc-parity.localhost:47731/violet.html\n", "settle": 2.0},
    {"name": "sad-tab", "kill_renderers": True, "settle": 2.5},
    {"name": "sad-tab-reloaded", "keys": ["cmd", "r"], "settle": 2.5},
    {"name": "sad-tab-back", "keys": ["cmd", "["], "settle": 1.5},
    {"name": "http-sign-in-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "http-sign-in", "type": "openarc-parity.localhost:47731/auth.html\n", "settle": 2.5,
     "composite": "both"},
    {"name": "http-sign-in-filled", "type": "parity\tsecret\n", "settle": 2.5, "composite": "both"},
    {"name": "http-sign-in-back", "keys": ["cmd", "["], "settle": 1.5},
]
SCENARIO.extend(OVER_PAGE_STEPS)

# The update toast over the dock, as the Mac app's updater shows it once an update is downloaded, or once one failed
# to install (`OPENARC_PARITY_UPDATE_TOAST`, which only a parity copy reads): the pill above the dock, the list ending
# above it. Both copies start again without it after.
UPDATE_STEPS: list[dict] = [
    {"name": "update-toast", "relaunch_defaults": {}, "relaunch_env": {"OPENARC_PARITY_UPDATE_TOAST": "ready"},
     "settle": 2.5},
    {"name": "update-toast-failed", "relaunch_defaults": {}, "relaunch_env": {"OPENARC_PARITY_UPDATE_TOAST": "failed"},
     "settle": 2.5},
    {"name": "update-toast-gone", "relaunch_defaults": {}, "settle": 2.5},
]
SCENARIO.extend(UPDATE_STEPS)

# After an update: both copies start again as the build's version with an older one stored as the last version run,
# so the sidebar offers the new version's notes on a card above the dock. The card alone is compared (at most 2 %
# apart), then pressed in both: the release notes page opens in a new tab at the version's anchor and the card goes.
WHATS_NEW_STEPS: list[dict] = [
    {"name": "whats-new-card", "seeded_profile": True, "whats_new": True, "settle": 2.5},
]
SCENARIO.extend(WHATS_NEW_STEPS)

# A Peek card and a small window whose page's renderer ends (killed, as a crash ends it) close, as the Mac app closes
# them rather than leave them empty; the window's own page behind shows the crash page, which Reload takes back. With
# the small window gone a GPUI copy in the background has no key window, whose menus GPUI enables only, so its Reload
# goes through the control file.
CRASH_CLOSES_STEPS: list[dict] = [
    # Back must return to the pinned fixture page, not the release notes opened by the previous group.
    {"name": "crash-peek-page-open", "seeded_profile": True, "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "crash-peek-page", "type": "openarc-parity.localhost:47731/peek.html\n", "settle": 2.0},
    {"name": "crash-peek-open", "peek": "shift_click", "page": "peek.html", "at": [400, 300], "record": 1.0,
     "settle": 1.5},
    {"name": "crash-peek-gone", "kill_renderers": True, "settle": 2.5, "composite": "both"},
    {"name": "crash-peek-reloaded", "keys": ["cmd", "r"], "settle": 2.5},
    {"name": "crash-peek-back", "keys": ["cmd", "["], "settle": 1.5},
    {"name": "crash-small-window", "windows": "small", "url": "openarc-parity.localhost:47731/green.html",
     "settle": 2.5},
    {"name": "crash-small-window-gone", "windows": "kill", "settle": 2.5},
    {"name": "crash-small-window-reloaded", "keys": ["cmd", "r"], "gpui_control": "action openarc::Reload",
     "settle": 2.5},
]
SCENARIO.extend(CRASH_CLOSES_STEPS)

# View ▸ Developer ▸ Developer Tools on the Mac's Chrome engine: the engine's tools window docked beside the page as a
# borderless child window, the page's frame shrinking (`browser.devtools.dockSide` 0 right, 1 bottom, 2 left), and
# the item again closing them; with 3 the tools open in a window of their own and Developer gains Dock Developer Tools
# to Right. Both copies start again with each side; the last step docks them to the right again.
DEVTOOLS = {"menubar_press": "View > Developer > Developer Tools", "gpui_action": "openarc::ShowDeveloperTools",
            "capture": "window", "composite": "both"}
# Input in the docked tools (`devtools_step`), at CSS pixels of tools docked at the right (337 pt wide, where the
# panel tabs past Elements sit behind the overflow button): the wheel over the Styles pane, the Computed and Styles
# tabs under it, and the close button at the toolbar's end, which docked tools show.
DEVTOOLS_INPUT = {"capture": "window", "composite": "both"}
DEVTOOLS_STEPS: list[dict] = [
    # Docked at once: no window of their own shows on the way (`watch_windows` seconds after the item).
    {"name": "devtools-right", **DEVTOOLS, "watch_windows": 2.5, "settle": 1.0},
    {"name": "devtools-right-scrolled", **DEVTOOLS_INPUT, "devtools_cdp": ["wheel", 170, 640, 400], "settle": 1.5},
    {"name": "devtools-right-computed", **DEVTOOLS_INPUT, "devtools_cdp": ["click", 90, 495], "settle": 1.5},
    {"name": "devtools-right-styles", **DEVTOOLS_INPUT, "devtools_cdp": ["click", 25, 495], "settle": 1.5},
    {"name": "devtools-right-close-button", **DEVTOOLS_INPUT, "devtools_cdp": ["click", 317, 14], "settle": 2.0},
    {"name": "devtools-right-again", **DEVTOOLS, "watch_windows": 2.5, "settle": 1.0},
    {"name": "devtools-right-closed", **DEVTOOLS, "settle": 2.0},
    {"name": "devtools-bottom-ready", "relaunch_defaults": {"browser.devtools.dockSide": 1}, "settle": 2.5},
    {"name": "devtools-bottom", **DEVTOOLS, "settle": 3.0},
    {"name": "devtools-bottom-closed", **DEVTOOLS, "settle": 2.0},
    {"name": "devtools-left-ready", "relaunch_defaults": {"browser.devtools.dockSide": 2}, "settle": 2.5},
    {"name": "devtools-left", **DEVTOOLS, "settle": 3.0},
    {"name": "devtools-left-closed", **DEVTOOLS, "settle": 2.0},
    {"name": "devtools-window-ready", "relaunch_defaults": {"browser.devtools.dockSide": 3}, "settle": 2.5},
    {"name": "devtools-window-menus", "menubar": True},
    {"name": "devtools-window", **DEVTOOLS, "settle": 3.0},
    {"name": "devtools-window-closed", **DEVTOOLS, "settle": 2.0},
    {"name": "devtools-docked-again", "relaunch_defaults": {"browser.devtools.dockSide": 0}, "settle": 2.5},
]
SCENARIO.extend(DEVTOOLS_STEPS)

# An extension's side panel (`chrome.sidePanel`): both copies start again with the run's extension
# (`parity/side-panel-extension`, whose toolbar button opens its panel) pinned; its button slides the panel in from
# the window's edge (0.08 s, the sidebar's curve), the page making room once it lands, and the panel's close button
# slides it out. Both start again without the extension after.
SIDE_PANEL_EXTENSION = "gkpffalogfklkkcclmgigohilpahcaec"
SIDE_PANEL_STEPS: list[dict] = [
    {"name": "side-panel-ready", "relaunch_defaults": {"browser.extensions.pinnedExtensionIDs": [SIDE_PANEL_EXTENSION]},
     "relaunch_args": [f"--load-extension={HERE / 'side-panel-extension'}"], "settle": 3.5},
    # Its toolbar action from Extensions ▸ its item: the pinned buttons show only under the pointer.
    {"name": "side-panel-open", "menubar_item": "Extensions > Parity Side Panel",
     "gpui_control": f"open-extension {SIDE_PANEL_EXTENSION}", "record": 0.8},
    {"name": "side-panel", "settle": 1.5},
    # The gap before the panel resizes it (pointer): held 100 pt toward the page, its line shows and the panel is
    # 460 pt wide; let go, it stays so; carried 300 pt the other way it stops at 280 pt.
    {"name": "side-panel-resize", "drag": "browser.extensions.resize", "by": [-100, 0], "hold": True, "settle": 0.8,
     "pointer": True},
    {"name": "side-panel-resized", "settle": 1.0},
    {"name": "side-panel-resize-narrow", "drag": "browser.extensions.resize", "by": [300, 0], "settle": 1.0,
     "pointer": True},
    {"name": "side-panel-close", "press": "browser.extension-panel.close", "record": 0.8},
    {"name": "side-panel-closed", "settle": 1.5},
    {"name": "side-panel-done", "relaunch_defaults": {"browser.extensions.pinnedExtensionIDs": []}, "settle": 2.5},
]
SCENARIO.extend(SIDE_PANEL_STEPS)

# The chat panel (docs/chat.md): View ▸ Show Chat (⌘B) slides it in on the window's edge across from the sidebar, the
# page narrowing at once, and Hide Chat slides it out; File ▸ New Chat (⌘⇧O) shows it with a new chat. The GPUI copy, whose
# menus a background window leaves off, takes the actions through the control file. Each copy keeps its own chats
# (`Chat-<suffix>`); the agent folder is shared, so both ask for the same step first (install or sign in).
CHAT_STEPS: list[dict] = [
    # The menu items, as ⌘B is Format ▸ Bold's too in AppKit's menus, which a key over accessibility finds first.
    {"name": "chat-show", "menubar_item": "View > Show Chat", "gpui_control": "action openarc::ToggleChat",
     "record": 0.6},
    {"name": "chat-panel", "settle": 1.5},
    {"name": "chat-hide", "menubar_item": "View > Hide Chat", "gpui_control": "action openarc::ToggleChat",
     "record": 0.6},
    {"name": "chat-hidden", "settle": 1.0},
    {"name": "chat-new", "menubar_item": "File > New Chat", "gpui_control": "action openarc::NewChat", "settle": 1.5},
    {"name": "chat-new-hidden", "menubar_item": "View > Hide Chat", "gpui_control": "action openarc::ToggleChat",
     "settle": 1.0},
]
SCENARIO.extend(CHAT_STEPS)

# Hide Space Header (the Space menu): every Space's title row goes, its pinned tabs moving up; shown again after. Control-`
# steps the tab switcher back as Control-Shift-Tab does. A JSON document of a site in Developer Mode (127.0.0.1 is one
# by default) shows in the JSON viewer. They run only when named, as the first two start both copies again.
GAP_POLISH_STEPS: list[dict] = [
    {"name": "space-header-hidden", "relaunch_defaults": {"browser.settings.showsSpaceHeader": False}, "settle": 3.0,
     "by_name": True},
    {"name": "space-header-shown", "relaunch_defaults": {"browser.settings.showsSpaceHeader": None}, "settle": 3.0,
     "by_name": True},
    {"name": "tab-switcher-grave", "keys": ["ctrl", "`"], "flags": "ctrl", "settle": 1.5, "by_name": True},
    {"name": "tab-switcher-grave-back", "keys": ["ctrl", "`"], "settle": 0.8, "by_name": True},
    {"name": "tab-switcher-grave-chosen", "flags": "", "settle": 1.2, "by_name": True},
    {"name": "json-viewer-open", "keys": ["cmd", "l"], "settle": 0.5, "by_name": True},
    {"name": "json-viewer", "type": f"127.0.0.1:{PORT}/data.json\n", "settle": 3.0, "by_name": True},
    {"name": "json-viewer-back", "keys": ["cmd", "["], "settle": 1.5, "by_name": True},
]
SCENARIO.extend(GAP_POLISH_STEPS)

# The Chat button (Settings › Chat & Agents › Show Chat Button) with the site toolbar on: at the toolbar's far end,
# past every item, then pressed (its symbol in the primary text's color) while the panel shows. Both copies start
# again with the setting and the toolbar, and again without them after.
CHAT_BUTTON_STEPS: list[dict] = [
    {"name": "chat-button", "relaunch_defaults": {"browser.settings.chatButtonShown": True,
                                                  "browser.settings.siteURLToolbarEnabled": True}, "settle": 2.5},
    {"name": "chat-button-pressed", "menubar_item": "View > Show Chat", "gpui_control": "action openarc::ToggleChat",
     "settle": 1.5},
    {"name": "chat-button-done", "relaunch_defaults": {"browser.settings.chatButtonShown": False,
                                                       "browser.settings.siteURLToolbarEnabled": False}, "settle": 2.5},
]
SCENARIO.extend(CHAT_BUTTON_STEPS)

# A sidebar tab carried out of its window with the real pointer: into the window behind, which shows it, and past
# every window, which opens a Blank Window with it there.
TAB_MOVE_STEPS: list[dict] = [
    {"name": "tab-move-window", "windows": "new", "settle": 1.5},
    {"name": "tab-move-bar-closed", "windows": "keys", "keys": ["escape"], "settle": 1.0},
    # Both windows in the Window menu, the first one first.
    {"name": "window-menu-order", "menubar": True, "window_items": True},
    # The first window's left edge, which the new window (28 pt right and down) leaves uncovered.
    {"name": "tab-move-to-window", "windows": "drag_out", "press": "browser.sidebar.tab.", "label": "Orange",
     "to_window": [12, 400], "settle": 2.0, "pointer": True},
    {"name": "tab-move-window-closed", "windows": "close", "settle": 1.5},
    # Two tabs picked together (Orange shown, Google added with Command) go to the first window together.
    {"name": "tabs-move-window", "windows": "new", "settle": 1.5},
    {"name": "tabs-move-bar-closed", "windows": "keys", "keys": ["escape"], "settle": 1.0},
    {"name": "tabs-move-shown", "windows": "click", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 2.0},
    {"name": "tabs-move-to-window", "windows": "drag_out", "press": "browser.sidebar.tab.", "label": "Orange",
     "also": "Google", "to_window": [12, 400], "settle": 2.0, "pointer": True},
    {"name": "tabs-move-window-closed", "windows": "close", "settle": 1.5},
    # A Today tab's page goes along without loading again (`origin`: its document's start before and after).
    {"name": "tab-move-out", "windows": "drag_out", "press": "browser.sidebar.tab.", "label": "Violet",
     "to_window": [WINDOW_FRAME[2] + 200, 300], "settle": 2.5, "pointer": True,
     "origin": "violet.html"},
    {"name": "tab-move-out-closed", "windows": "close", "settle": 1.5},
    # File ▸ Blank Window: a window of the profile without Spaces, its own tabs under This Window.
    {"name": "blank-window", "windows": "new", "menu_path": "File > Blank Window",
     "gpui_action": "openarc::NewBlankWindow", "settle": 1.5},
    {"name": "blank-window-page", "windows": "keys", "type": "openarc-parity.localhost:47731/violet.html",
     "keys": ["return"], "settle": 2.5},
    {"name": "blank-window-closed", "windows": "close", "settle": 1.5},
]
SCENARIO.extend(TAB_MOVE_STEPS)

# Notes that follow up an action, Back, Forward and Reload with Command, Paste URL as New Tab, removing a visited page
# from the command bar, a small window's page in the Archive, and text dropped on the sidebar (run by name).
SMALL_GAPS_STEPS: list[dict] = [
    # Closing one Today tab is quiet. Restore Last Closed Tab still brings it back.
    {"name": "note-archived-select", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.5},
    {"name": "note-archived", "keys": ["cmd", "w"], "settle": 1.8},
    {"name": "note-archived-undo", "menubar_press": "File > Restore Last Closed Tab",
     "gpui_action": "openarc::RestoreLastClosedTab", "settle": 1.5},
    # A middle click on Back opens a tab in the visible sidebar without a note.
    {"name": "nav-click-page-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "nav-click-page", "type": "openarc-parity.localhost:47731/teal.html\n", "settle": 2.5},
    {"name": "nav-click-back", "nav_click": "back", "settle": 2.5},
    {"name": "nav-click-show", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 2.0},
    # Edit ▸ Paste URL as New Tab: the copy's pasteboard holds an address, which opens in a new tab.
    {"name": "paste-url-new-tab", "pasteboard": "openarc-parity.localhost:47731/green.html",
     "menubar_press": "Edit > Paste URL as New Tab", "gpui_action": "openarc::PasteUrlAsNewTab", "capture": "window",
     "settle": 2.5},
    # A visited page in the command bar: selected, its × at the row's end; Shift-Delete takes it out of the list.
    {"name": "suggestion-remove-visit-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "suggestion-remove-visit", "type": "openarc-parity.localhost:47731/peek.html\n", "settle": 2.5},
    {"name": "suggestion-remove-visit-back", "keys": ["cmd", "["], "settle": 2.0},
    {"name": "suggestion-remove-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "suggestion-remove-typed", "type": "peek", "settle": 1.5},
    {"name": "suggestion-remove-selected", "keys": ["down"], "settle": 1.0},
    {"name": "suggestion-removed", "keys": ["shift", "delete"], "settle": 1.2},
    {"name": "suggestion-remove-closed", "keys": ["escape"], "settle": 0.6},
    # A small window closed goes to the Archive: the Library's Archived Tabs list its page.
    {"name": "small-window-archive", "windows": "small", "url": "openarc-parity.localhost:47731/teal.html",
     "settle": 2.5},
    # With just one panel, Close Small Windows must have the same effect as closing it individually.
    {"name": "small-window-archive-closed", "windows": "close", "gpui_close_all": True, "settle": 1.5},
    # Restore must reopen the panel, leaving the tab in the browser window alone.
    {"name": "small-window-restore", "windows": "new", "menu_path": "File > Restore Last Closed Tab",
     "gpui_action": "openarc::RestoreLastClosedTab", "settle": 2.5},
    {"name": "small-window-restored-closed", "windows": "close", "settle": 1.5},
    {"name": "small-window-archive-library", "menubar_press": "Window > Open Library…",
     "gpui_action": "openarc::ViewLibrary", "capture": "window", "settle": 1.0},
    {"name": "small-window-archive-section", "press": "browser.library.section.archive", "settle": 1.5},
    {"name": "small-window-archive-library-closed", "press": "browser.library.back", "settle": 1.0},
    # A page that keeps Command-E for itself: the note says so once, with Edit Shortcut.
    {"name": "shortcut-kept-page-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "shortcut-kept-page", "type": "openarc-parity.localhost:47731/keys.html\n", "settle": 2.5},
    {"name": "shortcut-kept", "keys": ["cmd", "e"], "post": True, "settle": 1.5},
    # Move to from a tab's menu: "Moved to" the Space with Go to Space (the menu needs the pointer).
    {"name": "note-moved", "menu": "browser.sidebar.tab.", "label": "Orange", "right_click": True,
     "choose": "Move to > Work", "settle": 1.2, "pointer": True},
    # Text dragged from another app onto the sidebar opens as a search (the drag needs the pointer).
    {"name": "sidebar-text-drop", "drag_url": "rust ownership", "from": [600, 400], "to_element": "browser.sidebar.tab.",
     "label": "Violet", "settle": 2.5, "pointer": True},
]
SCENARIO.extend(dict(step, by_name=True) for step in SMALL_GAPS_STEPS)

# The parent page is Keys. Each panel has a different title and an address with tracking and a real parameter.
PANEL_LINK_STEPS: list[dict] = [
    {"name": "copy-panel-location", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "copy-panel-parent", "type": Pages.url("keys.html") + "\n", "settle": 2.0},
    {"name": "copy-panel-open", "peek": "shift_click", "page": "keys.html", "at": [400, 300], "record": 1.,
     "settle": 2.0},
    {"name": "copy-panel-url", "peek": "keys", "keys": ["cmd", "shift", "c"], "post_gpui": True, "record": 0.6,
     "expected_link": Pages.url("green.html?keep=1#ok")},
    {"name": "copy-panel-markdown", "peek": "keys", "keys": ["cmd", "alt", "shift", "c"], "post_gpui": True,
     "record": 0.6, "expected_link": f"[Green]({Pages.url('green.html?keep=1#ok')})"},
    {"name": "copy-panel-close", "peek": "keys", "keys": ["escape"], "record": 1., "settle": 1.0},
    {"name": "copy-small-open", "windows": "small", "url": Pages.url("teal.html?utm_source=test&keep=2#ok"),
     "settle": 2.5},
    {"name": "copy-small-url", "windows": "keys", "keys": ["cmd", "shift", "c"], "post_gpui": True,
     "expected_link": Pages.url("teal.html?keep=2#ok")},
    {"name": "copy-small-markdown", "windows": "keys", "keys": ["cmd", "alt", "shift", "c"], "post_gpui": True,
     "expected_link": f"[Teal]({Pages.url('teal.html?keep=2#ok')})"},
    {"name": "copy-small-close", "windows": "close", "settle": 1.0},
]
SCENARIO.extend(dict(step, by_name=True) for step in PANEL_LINK_STEPS)

# Where a window's close button sits, in points from its top left: both draw their controls in the sidebar.
CLOSE_BUTTON = (22, 23)


def browser_windows(copy: Copy) -> list[dict]:
    """The copy's browser windows on screen, the oldest first (window ids grow)."""
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    found = [w for w in found if w.get("layer") == 0 and w.get("is_on_screen") and w["bounds"]["width"] > 400
             and w.get("title") != "OpenArc Engine Host"]
    return sorted(found, key=lambda w: w["window_id"])


def drop_covered(copy: Copy, point: tuple) -> bool:
    """A window of the copy lies at the point (screen points) under another app's window."""
    if not any(w["bounds"]["x"] <= point[0] < w["bounds"]["x"] + w["bounds"]["width"]
               and w["bounds"]["y"] <= point[1] < w["bounds"]["y"] + w["bounds"]["height"]
               for w in browser_windows(copy)):
        return False
    top = run([str(BIN / "ax"), "topat", str(copy.pid), str(point[0]), str(point[1])], check=False).stdout.strip()
    return top.isdigit() and int(top) != copy.pid


def front_at(copy: Copy, point: tuple, timeout: float = 4.0) -> bool:
    """Brings the copy to the front until it is the active app and its window is the topmost at the point (screen
    points), activating and raising it again while either lags; False when it never got there."""
    deadline = time.monotonic() + timeout
    while True:
        run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
             f"{copy.pid})?.activate(options: [])"], check=False)
        run([str(BIN / "ax"), "raiseall", str(copy.pid)], check=False)
        pause(0.5)
        top = run([str(BIN / "ax"), "topat", str(copy.pid), str(point[0]), str(point[1])],
                  check=False).stdout.strip()
        # A press off every window (a drag from a place out of sight) needs only the app in front.
        if frontmost_pid() == copy.pid and top in (str(copy.pid), ""):
            return True
        if time.monotonic() > deadline:
            log(f"The {copy.kind} copy is not in front at {point}: front {frontmost_pid()}, topmost {top or '?'}")
            return False


def drag_pointer(copy: Copy, start: tuple, end: tuple) -> None:
    """The real pointer presses at `start`, carries to `end` (screen points) in 30 steps and lets go, the copy in
    front with all its windows."""
    run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
         f"{copy.pid})?.activate(options: [])"], check=False)
    pause(0.5)
    # Every window of the copy over the other apps', as a person who sees them all would have them. A raise can miss a
    # window while the activation settles (GPUI's first window stayed under the other copy's after the small window's
    # steps, and the tab dropped on it opened a Blank Window): until the copy's window under the drop point is the
    # topmost one there, the copy raises its windows again.
    covered = None
    for _ in range(4):
        run([str(BIN / "ax"), "raiseall", str(copy.pid)], check=False)
        pause(0.5)
        covered = drop_covered(copy, end)
        if not covered:
            break
        log(f"Another app's window over the {copy.kind} copy's at {end}: raised again")
    if covered:
        log(f"The {copy.kind} copy's window at {end} stays under another app's")
    script = ("import CoreGraphics; import Foundation\n"
              f"let s = CGPoint(x: {start[0]}, y: {start[1]}); let e = CGPoint(x: {end[0]}, y: {end[1]})\n"
              "func post(_ t: CGEventType, _ p: CGPoint) { CGEvent(mouseEventSource: nil, mouseType: t, "
              "mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap); usleep(16000) }\n"
              "post(.mouseMoved, s); post(.leftMouseDown, s)\n"
              "for i in 1...30 { let f = Double(i) / 30; post(.leftMouseDragged, CGPoint(x: s.x + (e.x - s.x) * f, "
              "y: s.y + (e.y - s.y) * f)) }\n"
              "post(.leftMouseUp, e)\n")
    run(["/usr/bin/swift", "-e", script], check=False)
    note_own_input()
    pause(0.3)


def page_origin(copy: Copy, url_part: str) -> str | None:
    """When the copy's page whose address holds `url_part` started its document, through its DevTools port."""
    answer = run(["node", str(HERE / "cdp.mjs"), str(copy.debugging_port()), url_part, "origin"], check=False)
    return answer.stdout.strip() or None if answer.returncode == 0 else None


def click_in_window(copy: Copy, window: dict, x: float, y: float, button: str = "left") -> None:
    """A background click at a point of the window, in points from its top left: cua-driver takes its screenshot's
    pixels."""
    bounds = window["bounds"]
    shot = cua("get_window_state", {"pid": copy.pid, "window_id": window["window_id"],
                                    "include_accessibility_tree": False,
                                    "screenshot_out_file": str(lane_dir() / "window-scale.png")})
    scale = shot.get("screenshot_width", bounds["width"]) / bounds["width"]
    cua("click", {"pid": copy.pid, "window_id": window["window_id"], "x": x * scale, "y": y * scale,
                  "button": button})
    note_own_input()


def windows_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    for copy in copies:
        windows = browser_windows(copy)
        newest = windows[-1] if windows else None
        if step["windows"] == "new":
            if copy.gpui:
                # GPUI enables a menu item only for its active window; a background copy takes the action itself.
                answer = copy.control(f"action {step.get('gpui_action', 'openarc::NewWindow')}")
                if answer != "ok":
                    result[f"{copy.kind}_problem"] = answer
            elif run([str(BIN / "ax"), "menubarpress", str(copy.pid), step.get("menu_path", "File > New Window")],
                     check=False).returncode:
                result[f"{copy.kind}_problem"] = f"no menu item {step.get('menu', 'File > New Window')}"
            if not wait_until(lambda: len(browser_windows(copy)) > len(windows), 10, 0.3):
                result[f"{copy.kind}_problem"] = "no new window"
        elif step["windows"] == "small":
            # Both ask where to go in a bar at the screen's top right first.
            if copy.gpui:
                answer = copy.control("action openarc::NewSmallWindow")
                if answer != "ok":
                    result[f"{copy.kind}_problem"] = answer
            elif run([str(BIN / "ax"), "menubarpress", str(copy.pid), "File > New Small Window"],
                     check=False).returncode:
                result[f"{copy.kind}_problem"] = "no menu item File > New Small Window"
            pause(1.5)
            copy.type(step["url"])
            copy.keys(["return"])
            if not wait_until(lambda: len(browser_windows(copy)) > len(windows), 10, 0.3):
                result[f"{copy.kind}_problem"] = "no small window"
        elif step["windows"] == "press":
            # GPUI builds a new window's accessibility tree once a client asks for it.
            if not wait_until(lambda: copy.press(step["press"]), 5, 0.5):
                result[f"{copy.kind}_problem"] = f"pressing {step['press']} failed"
            wait_until(lambda: len(browser_windows(copy)) < len(windows), 10, 0.3)
        elif step["windows"] == "click_at" and newest:
            # A background click at a point of the newest window, from its top right corner.
            x, y = step["from_right"]
            click_in_window(copy, newest, newest["bounds"]["width"] - x, y)
        elif step["windows"] == "keys":
            if "type" in step:
                copy.type(step["type"])
            if step.get("front"):
                # `front`: the copy comes to the front first, as a person's keys reach the app in front, and a click in
                # the window's page makes it the key window, as a person clicks into it: activating an app makes its
                # main window key, not a small window over it.
                run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
                     f"{copy.pid})?.activate(options: [])"], check=False)
                pause(0.8)
                if newest:
                    # The main window can cover the middle of the small window on activation.
                    # Its trailing edge is clear on the scenario display.
                    bounds = newest["bounds"]
                    click_at(bounds["x"] + bounds["width"] - 24, bounds["y"] + bounds["height"] / 2)
                    pause(0.3)
            # `post_gpui`: the GPUI copy's menus are off in the background, so its keys go to the window itself.
            copy.keys(step["keys"], post=copy.gpui and step.get("post_gpui", False))
        elif step["windows"] == "click" and newest:
            bounds = newest["bounds"]
            inside = [e for e in copy.elements(step["press"]) if e["label"].startswith(step.get("label", ""))
                      and e["frame"] and bounds["x"] <= e["frame"][0] < bounds["x"] + bounds["width"]
                      and bounds["y"] <= e["frame"][1] < bounds["y"] + bounds["height"]]
            if not inside:
                result[f"{copy.kind}_problem"] = f"no element {step['press']}* labelled {step.get('label')!r}"
                continue
            x, y, width, height = inside[0]["frame"]
            if copy.gpui:
                # The click's pointer would stay over the GPUI row, whose hover AppKit's background window never
                # shows: the row takes the press through the control file, in the front window.
                answer = copy.control(f"press-tab {step['label']}")
                if answer != "ok":
                    result[f"{copy.kind}_problem"] = answer
            else:
                click_in_window(copy, newest, x + width / 2 - bounds["x"], y + height / 2 - bounds["y"])
        elif step["windows"] == "drag_out" and newest:
            # The real pointer carries the newest window's row to a point of the screen (`to`, in points), the copy in
            # front, and lets go there.
            bounds = newest["bounds"]
            rows = [e for e in copy.elements(step["press"]) if e["label"].startswith(step.get("label", ""))
                    and e["frame"] and bounds["x"] <= e["frame"][0] < bounds["x"] + bounds["width"]
                    and bounds["y"] <= e["frame"][1] < bounds["y"] + bounds["height"]]
            if not rows:
                result[f"{copy.kind}_problem"] = f"no element {step['press']}* labelled {step.get('label')!r}"
                continue
            x, y, width, height = rows[0]["frame"]
            # `also`: the row labelled so picked first with Command held, so both go together.
            also = [e for e in copy.elements(step["press"]) if step.get("also") and e["label"].startswith(step["also"])
                    and e["frame"] and bounds["x"] <= e["frame"][0] < bounds["x"] + bounds["width"]
                    and bounds["y"] <= e["frame"][1] < bounds["y"] + bounds["height"]]
            if also:
                ax_, ay_, _, aheight = also[0]["frame"]
                front_at(copy, (ax_ + 40, ay_ + aheight / 2))
                # The window the rows are in on top of the copy's others: bringing the copy forward raised the window
                # that had the keyboard, and the click and the drag landed on the first window's rows under it.
                # A click on the strip of it the older window leaves uncovered (its page's trailing edge) brings it
                # forward with the keyboard, in both copies.
                click_at(bounds["x"] + bounds["width"] - 14, bounds["y"] + bounds["height"] / 2)
                # Command goes down before the click and up after it, as a hand's does: the window reads it held
                # until its release.
                run(["/usr/bin/swift", "-e", "import CoreGraphics; import Foundation\n"
                     f"let p = CGPoint(x: {ax_ + 40}, y: {ay_ + aheight / 2})\n"
                     "func command(_ down: Bool) { let e = CGEvent(keyboardEventSource: nil, virtualKey: 55, "
                     "keyDown: down); e?.type = .flagsChanged; e?.flags = down ? .maskCommand : []; "
                     "e?.post(tap: .cghidEventTap); usleep(30000) }\n"
                     "command(true)\n"
                     "for t in [CGEventType.leftMouseDown, .leftMouseUp] { let e = CGEvent(mouseEventSource: nil, "
                     "mouseType: t, mouseCursorPosition: p, mouseButton: .left); e?.flags = .maskCommand; "
                     "e?.post(tap: .cghidEventTap); usleep(30000) }\n"
                     "command(false)"], check=False)
                note_own_input()
                pause(0.6)
            elif step.get("also"):
                result[f"{copy.kind}_problem"] = f"no element labelled {step['also']!r}"
            origin = page_origin(copy, step["origin"]) if "origin" in step else None
            # `to_window`: from the first window's top left, wherever the run's display lies.
            to = (WINDOW_FRAME[0] + step["to_window"][0], WINDOW_FRAME[1] + step["to_window"][1])
            drag_pointer(copy, (x + 40, y + height / 2), to)
            if origin is not None:
                pause(1.0)
                after = page_origin(copy, step["origin"])
                result[f"{copy.kind}_reloaded"] = after != origin
            wait_until(lambda: len(browser_windows(copy)) != len(windows), 3, 0.3)
        elif step["windows"] == "kill":
            # The copy's page renderers end, as a crash ends them: a small window over its page closes.
            act({"kill_renderers": True}, copy)
            if not wait_until(lambda: len(browser_windows(copy)) < len(windows), 5, 0.3):
                result[f"{copy.kind}_problem"] = "the window stays"
            left = browser_windows(copy)
            if left and copy.window not in [w["window_id"] for w in left]:
                copy.window = left[0]["window_id"]
        elif step.get("gpui_close_all") and copy.gpui:
            if len(windows) != 2 or copy.window not in [w["window_id"] for w in windows]:
                result["gpui_problem"] = "expected the original browser and one small window"
                continue
            answer = copy.control("action openarc::CloseSmallWindows")
            if answer != "ok":
                result["gpui_problem"] = answer
            elif not wait_until(lambda: [w["window_id"] for w in browser_windows(copy)] == [copy.window], 10, 0.3):
                result["gpui_problem"] = "Close Small Windows did not leave just the original browser"
        elif step["windows"] == "close" and newest and len(windows) > 1:
            # The close button pressed over accessibility: a click there from cua-driver made the copy active for
            # a moment. `oldest` closes the oldest window instead of the newest.
            closing = windows[0] if step.get("oldest") else newest
            pressed = run([str(BIN / "ax"), "closewindow", str(copy.pid), str(closing["bounds"]["x"]),
                           str(closing["bounds"]["y"]), str(closing["window_id"])], check=False).returncode == 0
            note_own_input()
            if not pressed or not wait_until(lambda: len(browser_windows(copy)) < len(windows), 3, 0.3):
                click_in_window(copy, closing, *CLOSE_BUTTON)
            if not wait_until(lambda: len(browser_windows(copy)) < len(windows), 10, 0.3):
                result[f"{copy.kind}_problem"] = "the window stays"
            # The window the next steps capture, when the one they did closed.
            left = browser_windows(copy)
            if left and copy.window not in [w["window_id"] for w in left]:
                copy.window = left[0]["window_id"]
    pause(step.get("settle", 1.0))
    shots, frames = {}, {}
    for copy in copies:
        windows = browser_windows(copy)
        frames[copy.kind] = [[round(w["bounds"][key]) for key in ("x", "y", "width", "height")] for w in windows]
        if windows:
            path = out / f"{name}.{copy.kind}.png"
            run(["/usr/sbin/screencapture", "-x", "-o", f"-l{windows[-1]['window_id']}", str(path)])
            shots[copy.kind] = path
    # Every window's frame: a new window sits 28 pt right of and below the first, at its size.
    result["frames"] = frames
    if reference(name, "frames", frames.get("gpui")) != plain(frames.get("gpui")):
        result["frames_differ"] = True
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    if step["windows"] in ("click", "press", "drag_out"):
        # The first window, whose tab's page went to the new one.
        first = {copy.kind: copy.capture(out / f"{name}-first.{copy.kind}.png") for copy in copies}
        result["first_window"] = compare(f"{name}-first", first["gpui"], out)
    return result


def relaunch_frames_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """Both copies quit and start again: the frame each first window opens at, before the run places it, and the
    frame each keeps under the first window's autosave key then are compared. `forget` drops the kept frames first,
    so both open centered at their own size."""
    name = step["name"]
    result: dict = {"name": name, "frames": {}, "saved": {}}

    def key(copy: Copy) -> str:
        return f"NSWindow Frame OpenArc Window Default {copy.suffix}"

    for copy in copies:
        copy.stop()
        if step.get("forget"):
            run(["/usr/bin/defaults", "delete", copy.bundle_id, key(copy)], check=False)
    for copy in copies:
        copy.launch()
        copy.find_window()
    pause(step.get("settle", 4.0))
    for copy in copies:
        result["frames"][copy.kind] = list(copy.bounds())
        result["saved"][copy.kind] = run(["/usr/bin/defaults", "read", copy.bundle_id, key(copy)],
                                         check=False).stdout.strip()
    frames, saved = result["frames"], result["saved"]
    same = (reference(name, "frames", frames.get("gpui")) == plain(frames.get("gpui"))
            and reference(name, "saved", saved.get("gpui")) == saved.get("gpui"))
    result["frames_differ"] = not same
    result["differs"] = 0.0 if same else 1.0
    for copy in copies:
        copy.place()
        copy.elements("browser.sidebar.")
    return result


def relaunch_with_defaults(step: dict, copies: tuple[Copy, ...]) -> None:
    """Both copies quit, take these settings (`-bool`, `-int` or `-array` values, as the run writes its own) and start
    again where the run places them, with `relaunch_args` on their command line and `relaunch_env` in their
    environment; the step then captures the window as any other. The AppKit interface reads its settings once."""
    for copy in copies:
        copy.stop()
        # `relaunch_files`: files written under Application Support before it starts again, `{suffix}` in their
        # paths naming the copy's runtime suffix.
        for relative, content in step.get("relaunch_files", {}).items():
            path = SUPPORT / relative.format(suffix=copy.suffix)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
        # `relaunch_sql`: statements on each copy's stored session before it starts again.
        if step.get("relaunch_sql"):
            with sqlite3.connect(SUPPORT / f"Session-{copy.suffix}" / "OpenArc.sqlite") as connection:
                for statement in step["relaunch_sql"]:
                    connection.execute(statement)
        for key, value in step["relaunch_defaults"].items():
            if isinstance(value, bool):
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-bool", "YES" if value else "NO"])
            elif isinstance(value, int):
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-int", str(value)])
            elif isinstance(value, dict):
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-dict",
                     *(item for pair in value.items() for item in pair)])
            elif isinstance(value, str):
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-string", value])
            elif value is None:
                run(["/usr/bin/defaults", "delete", copy.bundle_id, key], check=False)
            else:
                run(["/usr/bin/defaults", "write", copy.bundle_id, key, "-array", *value])
    profiles = reversed(copies) if step.get("swap_profiles") else copies
    for copy, source in zip(copies, profiles):
        # `relaunch_urls`: fixture pages the copy starts with, as a link another app opens starts it.
        urls = tuple(Pages.url(page) for page in step.get("relaunch_urls", []))
        copy.launch(suffix=source.suffix, extra=step.get("relaunch_args"), env=step.get("relaunch_env"), urls=urls)
        copy.find_window()
    for copy in copies:
        copy.place()
        copy.elements("browser.sidebar.")


def wait_for_release_notes(copy: Copy, version: str) -> str | None:
    """The app's release link can redirect to the public site while the tab loads."""
    expected = {f"https://{host}/releases{slash}#{version}"
                for host in ("openarcbrowser.app", "openarcbrowser.app") for slash in ("", "/")}
    endpoint = f"http://127.0.0.1:{copy.debugging_port()}/json"

    def opened():
        try:
            with urllib.request.urlopen(endpoint, timeout=5) as answer:
                return next((page["url"] for page in json.load(answer)
                             if page.get("type") == "page" and page.get("url") in expected), None)
        except OSError:
            return None

    return wait_until(opened, 15, 0.5)


def whats_new_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """The "See what's new" card after an update (`WHATS_NEW_STEPS`): `<name>-card.compare.png` holds the cards
    alone, `card_differs` their share of differing pixels; `opened` the address each copy's new tab loaded."""
    name = step["name"]
    result: dict = {"name": name}
    version = plistlib.loads((copies[0].app / "Contents" / "Info.plist").read_bytes())["CFBundleShortVersionString"]
    relaunch_with_defaults({"relaunch_defaults": {
        "browser.whatsNew.lastRunVersion": "0.5.11", "browser.whatsNew.hintVersion": None,
        "browser.settings.onboardingCompleted": True}}, copies)
    pause(step.get("settle", 2.5))
    shots, cards = {}, {}
    for copy in copies:
        shots[copy.kind] = copy.capture(out / f"{name}.{copy.kind}.png")
        found = [e for e in copy.elements("browser.sidebar.whats-new")
                 if e["id"] == "browser.sidebar.whats-new" and e.get("frame")]
        if not found:
            result[f"{copy.kind}_problem"] = "no card"
            continue
        x, y, width, height = found[0]["frame"]
        window_x, window_y, window_width, _ = copy.bounds()
        image = Image.open(shots[copy.kind])
        scale = image.width / window_width
        cards[copy.kind] = out / f"{name}-card.{copy.kind}.png"
        image.crop(tuple(round(value * scale) for value in (
            x - window_x, y - window_y, x - window_x + width, y - window_y + height))).save(cards[copy.kind])
    result.update(compare(name, shots["gpui"], out))
    if len(cards) == len(copies):
        card = compare(f"{name}-card", cards["gpui"], out)
        result["card_differs"], result["card_compare"] = card["differs"], card["compare"]
        if card["differs"] > 0.02:
            result["card_problem"] = f"cards differ by {card['differs']:.1%}, more than 2 %"
    # A press opens the notes at the version's entry and takes the card away.
    for copy in copies:
        if not copy.press("browser.sidebar.whats-new"):
            result[f"{copy.kind}_problem"] = "card not pressed"
    pause(3.0)
    opened = {}
    for copy in copies:
        opened[copy.kind] = wait_for_release_notes(copy, version)
        if opened[copy.kind] is None:
            result.setdefault(f"{copy.kind}_problem", f"no release notes at #{version}")
        if any(e["id"] == "browser.sidebar.whats-new" for e in copy.elements("browser.sidebar.whats-new")):
            result[f"{copy.kind}_problem"] = "the card stayed after the press"
        copy.capture(out / f"{name}-opened.{copy.kind}.png")
    result["opened"] = opened
    return result


def whats_new_open_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """Help ▸ What's New in OpenArc (`whats_new_open: "menu"`, its item pressed with the copy in front, where GPUI
    enables its menus) or the command bar's What's New command (`"command"`, typed and chosen with Return): the release
    notes open in a new tab at the version's entry (`opened`)."""
    name = step["name"]
    result: dict = {"name": name}
    version = plistlib.loads((copies[0].app / "Contents" / "Info.plist").read_bytes())["CFBundleShortVersionString"]
    for copy in copies:
        x, y, width, height = copy.bounds()
        if not front_at(copy, (x + width / 2, y + height / 2)):
            result[f"{copy.kind}_problem"] = "not in front"
        if step["whats_new_open"] == "menu":
            pressed = run([str(BIN / "ax"), "menubarpress", str(copy.pid), "Help > What's New in OpenArc"],
                          check=False).returncode == 0
            note_own_input()
            if not pressed:
                result[f"{copy.kind}_problem"] = "no Help > What's New in OpenArc"
        else:
            copy.keys(["cmd", "t"])
            pause(0.8)
            copy.type("What's New")
            pause(1.2)
            copy.capture(out / f"{name}-typed.{copy.kind}.png")
            copy.keys(["return"], post=True)
    pause(step.get("settle", 3.0))
    opened = {}
    for copy in copies:
        opened[copy.kind] = wait_for_release_notes(copy, version)
        if opened[copy.kind] is None:
            result.setdefault(f"{copy.kind}_problem", f"no release notes at #{version}")
    result["opened"] = opened
    shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
    result.update(compare(name, shots["gpui"], out))
    return result


# MARK: - Web-app windows

# An installed site's own window: each copy starts a second process for an app bundle the run writes (`Info.plist`
# with the keys an install records, no launcher: the copy is started with `--web-app-bundle=` as the launcher starts
# it), on peek.html, whose whole page links to green.html. The window at rest, the app's menus, a click on the link
# (Back turns on, the title follows), Back, and the window closed, which quits the app. The app's profile loads the
# smoke test's extension, which its Extensions button's control center lists.
WEB_APP_STEPS: list[dict] = [
    {"name": "webapp-window", "web_app": "open", "settle": 2.5},
    {"name": "webapp-menus", "web_app": "menubar"},
    # More's menu, listed with what is on, then its Zoom In: the page zooms to 110 %; Actual Size takes it back.
    {"name": "webapp-zoomed", "web_app": "more", "choose": "Zoom In", "settle": 1.5},
    {"name": "webapp-zoom-reset", "web_app": "more", "choose": "Zoom to Actual Size", "settle": 1.5},
    # Find in page from ⌘F, its text typed (the page's one word), and Escape.
    {"name": "webapp-find", "web_app": "keys", "keys": ["cmd", "f"], "settle": 1.0},
    {"name": "webapp-find-typed", "web_app": "type", "text": "Peek", "settle": 1.5},
    {"name": "webapp-find-closed", "web_app": "keys", "keys": ["escape"], "settle": 1.0},
    {"name": "webapp-link", "web_app": "click", "at": [400, 300], "settle": 2.0},
    {"name": "webapp-back", "web_app": "keys", "keys": ["cmd", "["], "settle": 2.0},
    # Extensions: the site control center under the button, as the browser window's; Escape closes it.
    {"name": "webapp-extensions", "web_app": "popup", "press": "browser.webapp.extensions", "settle": 1.5},
    # While it shows, the Extensions button shows itself selected.
    {"name": "webapp-extensions-selected", "web_app": "panel", "settle": 1.0},
    # Its keys work in the app's window as in the browser window: Dark Mode for This Site turns the page around (and
    # back), Capture grays the page for outlining, New Boost opens the editor beside the window.
    {"name": "webapp-dark", "web_app": "panel", "press": "browser.site-control.dark-mode", "settle": 2.0},
    {"name": "webapp-dark-back", "web_app": "panel", "press": "browser.site-control.dark-mode", "settle": 2.0},
    {"name": "webapp-capture", "web_app": "panel", "press": "browser.site-control.capture", "settle": 1.5,
     "composite": True},
    {"name": "webapp-new-boost", "web_app": "panel", "press": "browser.site-control.boost", "settle": 1.5,
     "popup": True, "close_press": "browser.boost-editor.close"},
    {"name": "webapp-closed", "web_app": "close", "settle": 1.5},
]
SCENARIO.extend(WEB_APP_STEPS)
WEB_APP_PORTS = {"peer": LANE_PORTS + 2, "gpui": LANE_PORTS + 3}
WEB_APPS: dict[str, int] = {}


def web_app_bundle(copy: Copy) -> Path:
    """The app bundle the copy's app starts for: its own identifier, so each keeps its data apart."""
    bundle = lane_dir() / "web-apps" / f"Parity {copy.kind}.app"
    (bundle / "Contents").mkdir(parents=True, exist_ok=True)
    info = {
        "CFBundleIdentifier": f"com.levochkaa.OpenArc.webapp.{copy.suffix}",
        "CFBundleName": "Parity",
        "CFBundlePackageType": "APPL",
        "OpenArcWebAppIdentifier": f"app-{copy.suffix}",
        "OpenArcWebAppName": "Parity",
        "OpenArcWebAppStartURL": Pages.url("peek.html"),
        "OpenArcWebAppScopeURL": f"http://{HOST}:{PORT}/",
        "OpenArcWebAppProfileDirectoryName": "Default",
        "OpenArcWebAppProfileName": "Personal",
        "OpenArcHostBundlePath": str(copy.app),
    }
    (bundle / "Contents" / "Info.plist").write_bytes(plistlib.dumps(info))
    return bundle


def web_app_window(copy: Copy) -> dict | None:
    pid = WEB_APPS.get(copy.kind)
    if not pid:
        return None
    found = [w for w in cua("list_windows", {"pid": pid}).get("windows", []) if w.get("layer") == 0
             and w.get("is_on_screen") and w["bounds"]["width"] > 400 and w.get("title") != "OpenArc Engine Host"]
    return max(found, key=lambda w: w["bounds"]["width"] * w["bounds"]["height"], default=None)


def web_app_copy(copy: Copy) -> types.SimpleNamespace:
    """The copy's web app as `capture_popups` takes a copy: its process, window and popover."""
    app = types.SimpleNamespace(kind=copy.kind, gpui=copy.gpui, pid=WEB_APPS[copy.kind])
    app.window = (web_app_window(copy) or {}).get("window_id")

    def bounds() -> tuple:
        window = web_app_window(copy)
        b = window["bounds"] if window else {"x": 0, "y": 0, "width": 0, "height": 0}
        return (round(b["x"]), round(b["y"]), round(b["width"]), round(b["height"]))

    app.bounds = bounds
    app.popup = lambda: Copy.popup(app)

    def capture(path: Path) -> Path:
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{app.window}", str(path)])
        return path

    app.capture = capture
    app.keys = lambda keys: run([str(BIN / "ax"), "key", str(app.pid), "+".join(keys)], check=False)
    return app


def web_app_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    for copy in copies:
        bundle = web_app_bundle(copy)
        if step["web_app"] == "open":
            arguments = [f"--web-app-bundle={bundle}", "--no-activate", "--parity-background", "--use-mock-keychain",
                         f"--openarc-engine={ENGINE}", f"--remote-debugging-port={WEB_APP_PORTS[copy.kind]}",
                         f"--load-extension={ROOT / 'script' / 'smoke_test' / 'fixtures' / 'extension'}",
                         # The web app's own socket: the default one is the person's OpenArc's.
                         f"--agent-socket=/tmp/oa-parity-{copy.kind}{LANE_TAG}-web-app.sock"]
            shutil.rmtree(SUPPORT / f"Session-web-app-app-{copy.suffix}", ignore_errors=True)
            log_path = lane_dir() / f"{copy.kind}-web-app.log"
            placed = ["--env", f"OPENARC_PARITY_DISPLAY={DISPLAY[0].display_id}"] if DISPLAY[0] is not None else []
            if FRONT_ALLOWED:
                placed += ["--env", "OPENARC_PARITY_ALLOW_FRONT=1"]
            start_app(copy.app, arguments, placed, log_path)

            def app_pid():
                output = run(["/usr/bin/pgrep", "-f", f"web-app-bundle={bundle}"], check=False).stdout.split()
                return int(output[0]) if output else None

            WEB_APPS[copy.kind] = wait_until(app_pid, 20, 0.2)
            if not WEB_APPS[copy.kind] or not wait_until(lambda: web_app_window(copy), 30, 0.5):
                result[f"{copy.kind}_problem"] = "no web-app window"
                continue
            window = web_app_window(copy)
            x, y, width, height = WINDOW_FRAME
            cua("set_window_frame", {"pid": WEB_APPS[copy.kind], "window_id": window["window_id"], "x": x, "y": y,
                                     "width": 1120, "height": 760})
        elif step["web_app"] == "menubar":
            result[f"{copy.kind}_menus"] = run([str(BIN / "ax"), "menubar", str(WEB_APPS.get(copy.kind, 0))],
                                               check=False).stdout.splitlines()
        elif step["web_app"] == "click":
            answer = run(["node", str(HERE / "cdp.mjs"), str(WEB_APP_PORTS[copy.kind]), "peek.html", "click",
                          *[str(value) for value in step["at"]]], check=False)
            if answer.returncode:
                result[f"{copy.kind}_problem"] = answer.stderr.strip()
        elif step["web_app"] == "keys":
            run([str(BIN / "ax"), "key", str(WEB_APPS.get(copy.kind, 0)), "+".join(step["keys"])], check=False)
            note_own_input()
        elif step["web_app"] == "type":
            run([str(BIN / "ax"), "type", str(WEB_APPS.get(copy.kind, 0)), step["text"]], check=False)
            note_own_input()
        elif step["web_app"] == "more":
            # More's menu opens over accessibility, its items are read, and one is chosen, which closes it.
            pid = str(WEB_APPS.get(copy.kind, 0))
            run([str(BIN / "ax"), "press", pid, "browser.webapp.more"], check=False)
            # A new window's accessibility tree is built once a client asks for it: the first answer can be empty.
            result[f"{copy.kind}_more"] = wait_until(
                lambda: run([str(BIN / "ax"), "menuitems", pid], check=False).stdout.splitlines(), 5, 0.3) or []
            if run([str(BIN / "ax"), "menupress", pid, step["choose"]], check=False).returncode:
                result[f"{copy.kind}_problem"] = f"no {step['choose']} in More"
            note_own_input()
        elif step["web_app"] == "close":
            window = web_app_window(copy)
            if window:
                # The close button in the toolbar: a background app's menus take no ⌘W. Pressed over accessibility,
                # as cua-driver's click made the app active for a moment; its click if that does not close it.
                pressed = run([str(BIN / "ax"), "closewindow", str(WEB_APPS[copy.kind]), str(window["bounds"]["x"]),
                               str(window["bounds"]["y"])], check=False).returncode == 0
                note_own_input()
                if not pressed or not wait_until(lambda: not web_app_window(copy), 3, 0.2):
                    click_in_window(types.SimpleNamespace(pid=WEB_APPS[copy.kind]), window, 21, 22)
                if not wait_until(lambda: not web_app_window(copy), 10, 0.2):
                    result[f"{copy.kind}_problem"] = "the window stays"
                # The app quits once its engine has closed its pages.
                closed = time.monotonic()
                if wait_until(lambda: not run(["/usr/bin/pgrep", "-f", f"web-app-bundle={bundle}"],
                                              check=False).stdout.strip(), 20, 0.3):
                    result[f"{copy.kind}_quit_s"] = round(time.monotonic() - closed, 1)
                else:
                    result[f"{copy.kind}_problem"] = "the app outlives its window"
                    result[f"{copy.kind}_quit_s"] = None
                    run(["/usr/bin/pkill", "-9", "-f", f"web-app-bundle={bundle}"], check=False)
            WEB_APPS.pop(copy.kind, None)
    if step["web_app"] == "panel":
        # The control center from the Extensions button, a key in it pressed, and the window after (with `composite`
        # the GPUI app's own windows over it), or with `popup` the panel the key opened; Escape (or `close_press`)
        # ends it.
        apps = tuple(web_app_copy(copy) for copy in copies if WEB_APPS.get(copy.kind))
        for app in apps:
            run([str(BIN / "ax"), "press", str(app.pid), "browser.webapp.extensions"], check=False)
            note_own_input()
        pause(1.0)
        for app in apps if "press" in step else ():
            # GPUI builds a new window's accessibility tree once a client asks for it.
            if not wait_until(lambda: run([str(BIN / "ax"), "press", str(app.pid), step["press"]],
                                          check=False).returncode == 0, 5, 0.5):
                result[f"{app.kind}_problem"] = f"no {step['press']}"
            note_own_input()
        pause(step.get("settle", 1.0))
        if step.get("popup"):
            result.update(capture_popups(name, apps, out, inset=step.get("popup_inset", 0), close=False))
        else:
            shots = {app.kind: capture_step_window(step, app, out / f"{name}.{app.kind}.png") for app in apps}
            if len(shots) == len(copies):
                result.update(compare(name, shots["gpui"], out))
            else:
                result["differs"] = 1.0
        for app in apps:
            if "close_press" in step:
                # Pressed until the panel goes: a new GPUI window may not answer the first press.
                wait_until(lambda: run([str(BIN / "ax"), "press", str(app.pid), step["close_press"]],
                                       check=False).returncode == 0 and not wait_until(app.popup, 1, 0.2), 5, 0.3)
            else:
                run([str(BIN / "ax"), "key", str(app.pid), "escape"], check=False)
        pause(0.8)
        return result
    if step["web_app"] == "popup":
        # Each app's popover, cut and placed as the browser windows' are, then Escape to the app.
        apps = tuple(web_app_copy(copy) for copy in copies if WEB_APPS.get(copy.kind))
        for app in apps:
            run([str(BIN / "ax"), "press", str(app.pid), step["press"]], check=False)
            note_own_input()
        pause(step.get("settle", 1.0))
        result.update(capture_popups(name, apps, out, close=False, gpui_arrow=11))
        for app in apps:
            run([str(BIN / "ax"), "key", str(app.pid), "escape"], check=False)
        pause(0.5)
        return result
    if step["web_app"] == "more":
        gpui = result.get("gpui_more", [])
        stored = reference(name, "more", gpui)
        result["more_missing"] = [item for item in stored if item not in gpui]
        result["more_new"] = [item for item in gpui if item not in stored]
    if step["web_app"] == "menubar":
        gpui = result.get("gpui_menus", [])
        stored = reference(name, "menus", gpui)
        result["menu_missing"] = [item for item in stored if item not in gpui]
        result["menu_extra"] = [item for item in gpui if item not in stored]
        result["differs"] = 0.0 if stored == plain(gpui) else 1.0
        return result
    pause(step.get("settle", 1.0))
    shots = {}
    for copy in copies:
        window = web_app_window(copy)
        if window:
            # The first accessibility request starts building a new GPUI window's tree.
            def read_title():
                return run([str(BIN / "ax"), "list", str(WEB_APPS[copy.kind]),
                            "browser.webapp.title"], check=False).stdout.strip()

            result[f"{copy.kind}_title"] = (wait_until(read_title, 5) or "") if step["web_app"] == "open" else read_title()
            if step["web_app"] == "open" and not result[f"{copy.kind}_title"]:
                result.setdefault(f"{copy.kind}_problem", "missing accessible web app title")
            path = out / f"{name}.{copy.kind}.png"
            run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(path)])
            shots[copy.kind] = path
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    elif step["web_app"] == "close":
        # Both apps quit with their window.
        result["differs"] = 0.0 if not shots else 1.0
    else:
        result["differs"] = 1.0
    return result


# MARK: - Peek

# A Shift-click on a link (peek.html is a link all over) opens it in Peek: the card springs out of a strip around the
# pointer while the page behind steps back and dims; Escape springs it back. The click goes in through each copy's
# DevTools port, so the pointer stays where it is and both cards grow from there. The window and the card's window over
# it are recorded together.
PEEK_STEPS: list[dict] = [
    {"name": "peek-page-open", "seeded_profile": True, "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "peek-page", "type": "openarc-parity.localhost:47731/peek.html\n", "settle": 2.0},
    {"name": "peek-open", "peek": "shift_click", "page": "peek.html", "at": [400, 300], "record": 1.0, "settle": 1.5,
     "card_color": "green"},
    # Another tab puts the card away with its page; its tab shown again brings it back in place, without the motion.
    {"name": "peek-other-tab", "peek": "press", "press": "browser.sidebar.tab.", "label": "Orange", "record": 1.0,
     "settle": 1.0, "no_card": True},
    # A second Shift-click must open a different card, leaving Green's page in the first one.
    {"name": "peek-second-page-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "peek-second-page", "type": "openarc-parity.localhost:47731/peek-second.html\n", "settle": 2.0},
    {"name": "peek-second-open", "peek": "shift_click", "page": "peek-second.html", "at": [400, 300],
     "record": 1.0, "settle": 1.5, "card_color": "blue"},
    {"name": "peek-tab-back", "peek": "press", "press": "browser.sidebar.tab.", "label": "Peek", "record": 1.0,
     "settle": 1.5, "card_color": "green"},
    {"name": "peek-second-back", "peek": "press", "press": "browser.sidebar.tab.", "label": "Second", "record": 1.0,
     "settle": 1.5, "card_color": "blue"},
    {"name": "peek-second-closed", "peek": "keys", "keys": ["escape"], "record": 1.0, "settle": 1.0, "no_card": True},
    # Restore from another tab with a card of its own. Only the closed card gets a new window.
    {"name": "peek-before-restore", "peek": "press", "press": "browser.sidebar.tab.", "label": "Peek",
     "record": 1.0, "settle": 1.0, "card_color": "green"},
    {"name": "peek-restore-owner", "peek": "keys", "keys": ["cmd", "shift", "t"], "physical": True,
     "record": 1.0, "settle": 1.5, "card_color": "blue", "reopen": True},
    {"name": "peek-restored-closed", "peek": "keys", "keys": ["escape"], "record": 1.0, "settle": 1.0,
     "no_card": True},
    {"name": "peek-second-page-back", "keys": ["cmd", "["], "settle": 1.5},
    {"name": "peek-first-again", "peek": "press", "press": "browser.sidebar.tab.", "label": "Peek", "record": 1.0,
     "settle": 1.5, "card_color": "green"},
    # Zoom and find in the card's page, as in a tab: the recording's last frame shows the card with them.
    {"name": "peek-zoomed", "peek": "keys", "keys": ["cmd", "="], "physical": True, "record": 0.6,
     "settle": 0.5, "zoom": (100, 110)},
    {"name": "peek-zoom-reset", "peek": "keys", "keys": ["cmd", "0"], "physical": True, "record": 0.6,
     "settle": 5.5, "zoom": (110, 100)},
    # AppKit's card takes ⌘F only as the key window of the app in front, so its find bar stays unchecked here; its
    # Escape then closes the card, which peek-closed does in GPUI.
    {"name": "peek-find", "peek": "keys", "keys": ["cmd", "f"], "record": 0.6, "settle": 0.5},
    {"name": "peek-find-closed", "peek": "keys", "keys": ["escape"], "record": 0.6, "settle": 0.5},
    # Reopen from the page. In the background the first Escape closes just the find bar.
    {"name": "peek-reopened", "peek": "shift_click", "page": "peek.html", "at": [400, 300], "record": 1.0,
     "settle": 1.5, "card_color": "green"},
    # The same with each copy in front, as a person zooms and finds there.
    {"name": "peek-front-zoomed", "peek": "keys", "keys": ["cmd", "="], "front": True, "record": 0.6, "settle": 0.5,
     "pointer": True, "zoom": (100, 110)},
    {"name": "peek-front-find", "peek": "keys", "keys": ["cmd", "f"], "post_gpui": True, "front": True, "record": 0.6, "settle": 0.5,
     "pointer": True},
    # A click into the card makes it the key window, so ⌘= and ⌘0 zoom its page, as a person's keys do.
    {"name": "peek-card-zoomed", "peek": "keys", "keys": ["cmd", "="], "front": True, "click_card": True,
     "record": 0.6, "settle": 0.5, "pointer": True, "zoom": (110, 125)},
    {"name": "peek-card-zoom-reset", "peek": "keys", "keys": ["cmd", "0"], "front": True, "record": 0.6,
     "settle": 5.5, "pointer": True, "zoom": (125, 100)},
    {"name": "peek-closed", "peek": "keys", "keys": ["escape"], "record": 1.0, "settle": 1.0, "no_card": True},
    # The native page now has the keyboard. Restore must still reach its browser window.
    {"name": "peek-restore-from-page", "peek": "keys", "keys": ["cmd", "shift", "t"], "physical": True,
     "record": 1.0, "settle": 1.5, "card_color": "green", "reopen": True},
    {"name": "peek-from-page-closed", "peek": "keys", "keys": ["escape"], "record": 1.0, "settle": 1.0,
     "no_card": True},
    {"name": "peek-page-back", "keys": ["cmd", "["], "settle": 1.5},
]
SCENARIO.extend(PEEK_STEPS)

# Chrome shares zoom between pages on the same host. Keep the original motion sequence and exercise
# keyboard routing separately, with independent zoom levels for the tab and its card.
PEEK_SOURCE = f"{HOST}:{PORT}/peek.html?separate-zoom"
PEEK_ZOOM_STEPS = [
    {"name": "peek-origin-page-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "peek-origin-page", "type": PEEK_SOURCE + "\n", "settle": 2.0},
    {"name": "peek-origin-open", "peek": "shift_click", "page": PEEK_SOURCE, "at": [400, 300],
     "record": 1.0, "settle": 1.5, "card_color": "green", "separate_zoom": True},
    {"name": "peek-origin-in", "peek": "keys", "keys": ["cmd", "="], "record": 0.6,
     "settle": 0.5, "zoom": (100, 110), "separate_zoom": True},
    {"name": "peek-origin-reset", "peek": "keys", "keys": ["cmd", "0"], "record": 0.6,
     "settle": 5.5, "zoom": (110, 100), "separate_zoom": True},
    {"name": "peek-origin-close", "peek": "keys", "keys": ["escape"], "record": 1.0, "no_card": True},
    {"name": "peek-origin-back", "keys": ["cmd", "["], "settle": 1.5},
]
SCENARIO.extend(PEEK_ZOOM_STEPS)

# MARK: - Site toolbar and bookmarks bar

# View ▸ Show Toolbar puts the site controls over the page and takes them out of the sidebar's header; Show Bookmarks
# Bar adds the fixture's bookmarks under it (Gray, and the folder Pages, whose panel a press opens). Customize
# Toolbar… shows the palette under the toolbar, a child window of AppKit's that the shell draws in its window.
BAR_STEPS: list[dict] = [
    {"name": "site-toolbar", "menubar_press": "View > Show Toolbar", "gpui_action": "openarc::ToggleSiteToolbar",
     "capture": "window", "settle": 1.0},
    {"name": "bookmarks-bar", "menubar_press": "View > Show Bookmarks Bar",
     "gpui_action": "openarc::ToggleBookmarksBar", "capture": "window", "settle": 1.0},
    {"name": "bookmarks-folder", "press": "browser.bookmarks.item.", "label": "Pages",
     "settle": 1.0},
    {"name": "bookmarks-folder-closed", "press": "browser.bookmarks.item.", "label": "Pages", "settle": 1.0},
    # Open again, Escape closes it while the page has the keys.
    {"name": "bookmarks-folder-again", "press": "browser.bookmarks.item.", "label": "Pages",
     "settle": 1.0},
    {"name": "bookmarks-folder-escape", "keys": ["escape"], "settle": 1.0},
    # The bars' empty places move the window; with them above the page its top strip does not.
    {"name": "window-move-toolbar", "window_move": [400, 24], "by": [50, 40], "pointer": True},
    {"name": "window-move-bookmarks-bar", "window_move": [1120, 57], "by": [-50, 40], "pointer": True},
    {"name": "window-move-page-top-bars", "window_move": [700, 95], "by": [50, 40], "moves": False,
     "pointer": True},
    {"name": "toolbar-customize", "menubar_press": "View > Customize Toolbar…",
     "gpui_action": "openarc::CustomizeToolbar", "capture": "window", "settle": 1.0},
    # With the real pointer: Copy Link carried to the bar's start, Split View carried off it, then the defaults back.
    {"name": "toolbar-item-moved", "drag": "browser.site.copy-url", "by": [-150, 0], "slow": True, "settle": 1.0,
     "pointer": True},
    {"name": "toolbar-item-removed", "drag": "browser.site.split-view", "by": [0, 200], "slow": True, "settle": 1.0,
     "pointer": True},
    {"name": "toolbar-customize-reset", "press": "browser.toolbar.customize-reset", "settle": 1.0},
    {"name": "toolbar-customize-done", "press": "browser.toolbar.customize-done", "settle": 1.0},
    # Gray carried past Pages along the bookmarks bar.
    {"name": "bookmark-moved", "drag": "browser.bookmarks.item.", "label": "Gray", "by": [75, 0], "slow": True,
     "settle": 1.0, "pointer": True},
    {"name": "bookmarks-bar-hidden", "menubar_press": "View > Show Bookmarks Bar",
     "gpui_action": "openarc::ToggleBookmarksBar", "capture": "window", "settle": 1.0},
    {"name": "site-toolbar-hidden", "menubar_press": "View > Hide Toolbar",
     "gpui_action": "openarc::ToggleSiteToolbar", "capture": "window", "settle": 1.0},
]
# They run only when named, as the bookmarks they add would show among the command bar's suggestions elsewhere.
for _step in BAR_STEPS:
    _step["bookmarks_fixture"] = True
SCENARIO.extend(BAR_STEPS)

# Moving the window with the real pointer (`window_move`, a place in the window): from the sidebar's header, the
# window's margins, the sidebar's empty places, its dock and the page's top strip; a press on the page does not. A
# double click on the header or a margin zooms the window (System Settings' choice on this Mac), on the sidebar it
# does nothing.
WINDOW_MOVE_STEPS: list[dict] = [
    {"name": "window-move-header", "window_move": [115, 22], "by": [60, 40], "pointer": True},
    {"name": "window-move-margin", "window_move": [1275, 400], "by": [-60, 30], "pointer": True},
    {"name": "window-move-top-margin", "window_move": [700, 4], "by": [40, 40], "pointer": True},
    {"name": "window-move-sidebar", "window_move": [120, 650], "by": [50, 30], "pointer": True},
    {"name": "window-move-dock", "window_move": [60, 795], "by": [50, -30], "pointer": True},
    {"name": "window-move-page-top", "window_move": [700, 25], "by": [50, 40], "pointer": True},
    {"name": "window-move-page", "window_move": [700, 400], "by": [50, 40], "moves": False, "pointer": True},
    {"name": "window-zoom-header", "window_move": [115, 22], "double_click": True, "pointer": True},
    {"name": "window-zoom-margin", "window_move": [1275, 400], "double_click": True, "pointer": True},
    # A double click on the sidebar's empty space opens a new tab (the command bar) and leaves the window in place;
    # Escape closes the bar.
    {"name": "window-zoom-sidebar", "window_move": [120, 650], "double_click": True, "moves": False,
     "pointer": True},
    {"name": "window-zoom-sidebar-closed", "keys": ["escape"], "settle": 1.0, "pointer": True},
]
SCENARIO.extend(WINDOW_MOVE_STEPS)

# Sidebar drags that rest or copy (pointer): Orange resting on the middle of Violet's row offers a Split View, the
# half it will take lit, and lands there in one; Violet resting in the sidebar's right margin goes on to the next
# Space; Google carried with Option onto the pinned rows leaves a copy there and stays in Today.
DRAG_EXTRA_STEPS: list[dict] = [
    {"name": "drag-split", "drag": "browser.sidebar.tab.", "label": "Orange", "by": [0, 41], "hold": True,
     "hold_for": 1.0, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-split-dropped", "settle": 1.5},
    {"name": "drag-margin-space", "drag": "browser.sidebar.tab.", "label": "A Long Article", "by": [110, 0],
     "hold": True, "hold_for": 1.2, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-margin-space-dropped", "settle": 1.0},
    {"name": "drag-copy", "drag": "browser.sidebar.tab.", "label": "Google", "by": [0, -154], "hold": True,
     "alt": True, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-copy-dropped", "settle": 1.0},
    # A link dragged from the page (peek.html is a link all over, to Green) into the sidebar under the rows opens there
    # as a background tab.
    {"name": "link-page-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "link-page", "type": "openarc-parity.localhost:47731/peek.html\n", "settle": 2.0},
    {"name": "link-dragged-in", "drag": "", "at": [700, 300, 2, 2], "by": [-600, 260], "slow": True, "settle": 1.5,
     "pointer": True},
]
for _step in DRAG_EXTRA_STEPS:
    _step["drag_extras"] = True
SCENARIO.extend(DRAG_EXTRA_STEPS)

# Tabs picked together (pointer, run by name): Command-click on Orange picks it with the tab shown, Green; Shift-click
# on Violet adds the rows from Green down to it; dragging Violet carries all four onto the pinned rows. Then, from the
# fixture again, Orange shown and Violet Command-clicked leave together on ⌘W.
PICK_STEPS: list[dict] = [
    {"name": "pick-command", "click": "browser.sidebar.tab.", "label": "Orange", "modifiers": ["cmd"],
     "pointer": True},
    {"name": "pick-shift", "click": "browser.sidebar.tab.", "label": "Violet", "modifiers": ["shift"],
     "pointer": True},
    {"name": "pick-drag", "drag": "browser.sidebar.tab.", "label": "Violet", "by": [0, -236], "hold": True,
     "slow": True, "settle": 1.0, "pointer": True},
    {"name": "pick-drag-dropped", "settle": 1.0},
    {"name": "pick-archive-shown", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.0},
    {"name": "pick-archive-picked", "click": "browser.sidebar.tab.", "label": "Violet", "modifiers": ["cmd"],
     "pointer": True},
    {"name": "pick-archive", "keys": ["cmd", "w"], "settle": 1.0},
    # A Today tab over the Favorites: the tiles make room for it in the order the drop would give, its tile among
    # them, and it lands there turning into a tile; another carried over them and back to the list leaves them as
    # they were.
    {"name": "drag-to-favorites", "drag": "browser.sidebar.tab.", "label": "Violet", "by": [60, -354], "hold": True,
     "hold_for": 0.8, "record_release": 0.6, "motion_crop": SIDEBAR_CROP, "slow": True, "settle": 1.0,
     "pointer": True},
    {"name": "drag-to-favorites-dropped", "settle": 1.0},
    {"name": "drag-favorites-leave", "drag": "browser.sidebar.tab.", "label": "Orange", "via": [60, -313],
     "by": [0, -96], "hold": True, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-favorites-leave-dropped", "settle": 1.0},
    # A tab let go on a closed folder goes in and its preview fades into the folder's row.
    {"name": "landing-folder-closed", "press": "browser.sidebar.folder.", "settle": 1.0},
    {"name": "landing-folder", "drag": "browser.sidebar.tab.", "label": "Google", "by": [0, -99], "hold": True,
     "record_release": 0.6, "motion_crop": SIDEBAR_CROP, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "landing-folder-dropped", "settle": 1.0},
]
for _step in PICK_STEPS:
    _step["drag_extras"] = True
SCENARIO.extend(PICK_STEPS)

# A web address dragged in from another app (pointer, run by name): let go over the sidebar's list it opens as a tab
# there, over the page the page goes to it.
DROP_URL_STEPS: list[dict] = [
    {"name": "drop-url-sidebar", "drag_url": f"http://{HOST}:{PORT}/blue.html", "from": [60, 720],
     "to_element": "browser.sidebar.tab.", "label": "Violet", "settle": 2.5, "pointer": True},
    {"name": "drop-url-page", "drag_url": f"http://{HOST}:{PORT}/violet.html", "from": [60, 720], "to": [700, 400],
     "settle": 2.5, "pointer": True},
]
SCENARIO.extend(DROP_URL_STEPS)

# No Favorites (both taken out through their menus; pointer, run by name): a Today tab held over the header shows the
# guide under it and the list moves down for it; carried into the guide's place the grid opens with the tab's tile, and
# let go there the tab lands as the first Favorite.
EMPTY_FAVORITES_STEPS: list[dict] = [
    {"name": "favorites-empty-red", "menu": "browser.sidebar.tab.", "label": "Red", "right_click": True,
     "choose": "Remove Favorite", "settle": 1.0, "pointer": True},
    {"name": "favorites-empty", "menu": "browser.sidebar.tab.", "label": "Teal", "right_click": True,
     "choose": "Remove Favorite", "settle": 1.0, "pointer": True},
    {"name": "favorites-guide", "drag": "browser.sidebar.tab.", "label": "Violet", "pick": "bottom", "by": [-116, -319],
     "hold": True,
     "slow": True, "settle": 1.0, "pointer": True},
    {"name": "favorites-guide-dropped", "settle": 1.0},
    {"name": "favorites-first", "drag": "browser.sidebar.tab.", "label": "Violet", "pick": "bottom", "by": [0, -316],
     "hold": True,
     "hold_for": 0.8, "record_release": 0.6, "motion_crop": SIDEBAR_CROP, "slow": True, "settle": 1.0,
     "pointer": True},
    {"name": "favorites-first-dropped", "settle": 1.0},
]
for _step in EMPTY_FAVORITES_STEPS:
    _step["drag_extras"] = True
SCENARIO.extend(EMPTY_FAVORITES_STEPS)

# A tab held over the page (pointer, run by name): past the sidebar the page shown before comes back and offers the
# half the tab would take beside it; let go, the two show in a Split View.
PAGE_SPLIT_STEPS: list[dict] = [
    {"name": "drag-page-split", "drag": "browser.sidebar.tab.", "label": "Violet", "pick": "top", "by": [800, 0],
     "hold": True,
     "hold_for": 0.8, "slow": True, "settle": 1.0, "pointer": True},
    {"name": "drag-page-split-dropped", "settle": 1.5},
]
for _step in PAGE_SPLIT_STEPS:
    _step["drag_extras"] = True
SCENARIO.extend(PAGE_SPLIT_STEPS)

# A page's context menu, as OpenArc lays it out (pointer, run by name): on the page itself, then on a link (peek.html
# is a link all over). Both copies' items are read and compared; the menu closes with Escape.
PAGE_MENU_STEPS: list[dict] = [
    {"name": "page-menu", "menu": "browser.page", "at": [700, 400, 40, 40], "right_click": True, "pointer": True},
    # An image's menu, and Capture Image…: the picture in the capture card over the page.
    {"name": "page-menu-image-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "page-menu-image-page", "type": "openarc-parity.localhost:47731/image.html\n", "settle": 2.0},
    {"name": "page-menu-image", "menu": "browser.page", "at": [700, 400, 40, 40], "right_click": True,
     "pointer": True},
    {"name": "page-menu-capture", "menu": "browser.page", "at": [700, 400, 40, 40], "right_click": True,
     "choose": "Capture Image…", "settle": 2.5, "composite": True, "pointer": True},
    {"name": "page-menu-capture-closed", "keys": ["escape"], "post": True, "settle": 1.0, "composite": True},
    {"name": "page-menu-link-open", "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "page-menu-link-page", "type": "openarc-parity.localhost:47731/peek.html\n", "settle": 2.0},
    {"name": "page-menu-link", "menu": "browser.page", "at": [700, 400, 40, 40], "right_click": True,
     "pointer": True},
    # One of OpenArc's own items, last as it leaves a Split View: the link opens beside the page.
    {"name": "page-menu-split", "menu": "browser.page", "at": [700, 400, 40, 40], "right_click": True,
     "choose": "Open Link in Split View", "settle": 2.5, "pointer": True},
]
for _step in PAGE_MENU_STEPS:
    _step["by_name"] = True
SCENARIO.extend(PAGE_MENU_STEPS)

# System Settings' Fill for a title bar's double click, set in each copy's own domain: the AppKit window zooms for it,
# and so does the GPUI window.
SCENARIO.append({"name": "window-zoom-fill", "window_move": [115, 22], "double_click": True, "pointer": True,
                 "launch_strings": {"AppleActionOnDoubleClick": "Fill"}, "drag_extras": True})


PEEK_COLORS = {"green": (46, 158, 91), "blue": (47, 111, 222)}


def peek_label_width(image: Image.Image) -> int | None:
    """Width of the white Green label, in recorded pixels. Ignore the header, zoom note and find bar."""
    w, h = image.size
    patch = image.crop((w * 2 // 5, h * 2 // 5, w * 4 // 5, h * 3 // 5)).convert("RGB")
    if any(abs(a - b) > 40 for a, b in zip(ImageStat.Stat(patch).median, PEEK_COLORS["green"])):
        return None
    box = patch.convert("L").point(lambda value: 255 if value > 200 else 0).getbbox()
    return box[2] - box[0] if box else None


def check_peek_zoom(motion: dict, expected: tuple[int, int], baseline: int | None,
                    times: list[float], widths: list[int | None]) -> None:
    """Check both endpoints against this copy's unzoomed page, including a second Zoom In and Actual Size."""
    before = max(i for i, t in enumerate(times) if t <= 0)
    start, end = widths[before], widths[-1]
    motion["zoom"] = {"expected_percent": expected, "base_px": baseline, "before_px": start, "after_px": end}
    if not baseline or not start or not end:
        motion["problem"] = "missing Green label before or after zoom, or no unzoomed reference"
        return

    def matches(width: int | None, percent: int) -> bool:
        # Rounding the two edges contributes up to one pixel to each measured width.
        scale = percent / 100
        return width is not None and abs(width - baseline * scale) <= 1 + scale

    if start == end or not matches(start, expected[0]) or not matches(end, expected[1]):
        motion["problem"] = f"expected {expected[0]}% to {expected[1]}% of {baseline}px, got {start}px to {end}px"
        return
    motion["zoom"]["reached_ms"] = round(next(t for t, w in zip(times, widths) if t > 0 and matches(w, expected[1])), 1)


def peek_page_height(image: Image.Image, color: str) -> int:
    """Count page pixels on a vertical line inside the card, left of the centered text."""
    x = image.width * 45 // 100
    column = image.crop((x, 0, x + 1, image.height)).convert("RGB")
    expected = PEEK_COLORS[color]
    return sum(all(abs(a - b) <= 40 for a, b in zip(column.getpixel((0, y)), expected)) for y in range(image.height))


def peek_document(files: list[Path], times: list[float], color: str) -> dict:
    """Independent diagnostics, not a readiness test. Find the card in the settled frame on either sidebar layout."""
    if not files or len(files) != len(times) or not times[0] < 0 < times[-1]:
        return {"unavailable": "missing frames around input"}
    final = load(files[-1])
    w, h = final.size
    target = PEEK_COLORS[color]

    def close(rgb, expected):
        return all(abs(a - b) <= 4 for a, b in zip(rgb, expected))

    def longest(flags):
        spans = (m.span() for m in re.finditer(b"\x01+", bytes(flags)))
        return max(spans, key=lambda p: p[1] - p[0], default=(0, 0))

    # The link targets have flat backgrounds and a single word in the middle. Stay below the settled label.
    row = final.crop((0, h * 3 // 4, w, h * 3 // 4 + 1))
    left, right = longest(close(row.getpixel((x, 0)), target) for x in range(w))
    mid, radius = (left + right) // 2, max(45, (right - left) // 5)
    if h < 80 or right - left <= 2 * radius or right - left < w // 4:
        return {"unavailable": "no settled Peek page or too small to sample"}

    # A fade over a neutral surface preserves the dominant channel. Require both margins to agree,
    # then look for the white letters against this frame's fill, even when both are still faint.
    channel, word = (1, 63) if color == "green" else (2, 47)
    ratio = (target[3 - channel] - target[0]) / (target[channel] - target[0])
    tint = partial = full = label = None
    for path, t in zip(files, times):
        with Image.open(path) as image:
            if image.size != (w, h):
                return {"unavailable": "frame size changed"}
            if t <= 0 or (full is not None and label is not None):
                continue
            patch = image.crop((mid - radius, 0, mid + radius + 1, h)).convert("RGB")
        pixels = patch.load()
        rows = []
        for y in range(h):
            rgb = pixels[0, y]
            tint_level = rgb[channel] - rgb[0]
            if (tint_level >= 8 and abs(rgb[3 - channel] - rgb[0] - ratio * tint_level) <= 5
                    and close(rgb, pixels[2 * radius, y])):
                rows.append(y)
        if len(rows) < 8:
            continue
        fill = pixels[0, rows[len(rows) // 2]]
        top, bottom = longest(close(pixels[0, y], fill) and close(pixels[2 * radius, y], fill) for y in range(h))
        if bottom - top < 8:
            continue
        if tint is None:
            tint = t
        if close(fill, target):
            if full is None:
                full = t
        elif full is None and partial is None:
            partial = t
        if label is not None:
            continue
        # Outside the visible document the bar, mask and owner can also contain bright text.
        band = patch.crop((0, top, patch.width, bottom))
        red, green, _ = band.split()
        ink = ImageChops.darker(red.point(lambda v: 255 if v > fill[0] + 5 else 0),
                                green.point(lambda v: 255 if v > fill[1] + 5 else 0))
        if box := ink.getbbox():
            x0, y0, x1, y1 = box
            width, height = x1 - x0, y1 - y0
            # The 48 pt words measure 63 and 47 px at the recorder's half scale. Allow for the opening transform.
            if (0.8 * word <= width <= 1.3 * word and 5 <= height <= 25 and abs(x0 + x1 - patch.width) <= 6
                    and 0.1 < ink.histogram()[255] / (width * height) < 0.9):
                label = t
    return {k: round(v, 2) if v is not None else None for k, v in (
        ("tint_ms", tint), ("partial_ms", partial), ("full_ms", full), ("label_ms", label),
        ("label_minus_full_ms", label - full if label is not None and full is not None else None))}


def peek_document_problem(document: dict) -> str | None:
    """Once a label is visible, the renderer swap must not keep blending its page with the old frame."""
    if reason := document.get("unavailable"):
        return f"Peek document unavailable: {reason}"
    partial, label, full = (document.get(k) for k in ("partial_ms", "label_ms", "full_ms"))
    if label is None or full is None:
        return "missing Peek page label or settled background"
    if partial is not None and (delay := full - max(partial, label)) > 16:
        return f"Peek page fade continued for {delay:.1f} ms after the label appeared"
    return None


def check_peek_closing(motion: dict, files: list[Path], before: int, blue: bool) -> None:
    """A later window list cannot tell whether the recording actually captured the card going away."""
    # The card and then the link filling peek-second.html or peek.html, sampled as in check_peek_card.
    for index, label, expected in ((before, "card", PEEK_COLORS["blue" if blue else "green"]),
                                   (-1, "page", (232, 130, 42) if blue else (216, 228, 240))):
        image = load(files[index])
        width, height = image.size
        rgb = ImageStat.Stat(image.crop((width // 2, height // 3, width * 3 // 4, height * 2 // 3))).median
        if any(abs(a - b) > 40 for a, b in zip(rgb, expected)):
            motion["problem"] = f"incomplete Peek closing recording: expected {label} RGB {expected}, got {rgb}"
            return


def check_peek_transition(motion: dict, opening: bool, times: list[float], heights: list[int],
                          original: int | None = None) -> None:
    """A new card grows into place. Returning to its tab should show it at full height immediately."""
    before = max(i for i, t in enumerate(times) if t <= 0)
    end = heights[-1]
    motion["page"] = {"initial_px": heights[before], "final_px": end, "original_px": original,
                      "changes_ms_px": [(round(times[i], 1), heights[i]) for i in range(before + 1, len(times))
                                        if heights[i] != heights[i - 1]]}
    if heights[before] > 1 or end <= 1:
        motion["problem"] = "expected the target page to appear after input"
        return
    first = next(i for i in range(before + 1, len(times)) if heights[i] > 1)
    if original is not None and abs(end - original) > 1:
        motion["problem"] = f"the Peek page was {original}px high, now {end}px"
    elif opening and not any(1 < h < end - 1 for h in heights[first:]):
        motion["problem"] = "no intermediate height captured while opening Peek"
    elif not opening and any(abs(h - end) > 1 for h in heights[first:]):
        motion["problem"] = "the restored Peek page changed height"


def check_peek_card(copy: Copy, color: str, windows: list[int], frames: Path) -> str | None:
    """Check the card's own window and its page. The main window capture alone only shows the dimmed tab."""
    if len(windows) != 1:
        return f"expected one {color} card, found {windows}"
    if windows[0] != copy.peek_windows.setdefault(color, windows[0]):
        return f"the {color} card was replaced"
    if len(set(copy.peek_windows.values())) != len(copy.peek_windows):
        return "two tabs share one Peek window"
    last = max(frames.glob("*.png"), key=lambda path: float(path.stem), default=None)
    if not last:
        return "no frame showing the card"
    image = load(last)
    # The middle of the page, away from the sidebar and the card's header. Allow for display color profiles.
    width, height = image.size
    patch = image.crop((width // 2, height // 3, width * 3 // 4, height * 2 // 3))
    rgb = ImageStat.Stat(patch).median
    expected = PEEK_COLORS[color]
    if any(abs(actual - target) > 40 for actual, target in zip(rgb, expected)):
        return f"expected the {color} card, got RGB {rgb}"
    return None


def peek_input(step: dict, copy: Copy, result: dict) -> float:
    if step["peek"] == "shift_click":
        # The release activates the link. Exclude Node startup, target lookup and the DevTools connection.
        port = copy.debugging_port()
        before = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        answer = run(["node", str(HERE / "cdp.mjs"), str(port), step["page"], "timed-click",
                      *[str(value) for value in step["at"]], "shift"], timeout=10)
        after = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
        stamps = json.loads(answer.stdout)
        if not before <= stamps["mousePressed"] <= stamps["mouseReleased"] <= after:
            raise RuntimeError(f"click outside the uptime interval {before}…{after}: {stamps}")
        result[f"{copy.kind}_click_ms"] = stamps
        return stamps["mouseReleased"]
    if step["peek"] == "press":
        sent = {}
        if problem := act(step, copy, sent):
            raise RuntimeError(problem)
        return sent[copy.kind]
    if step.get("physical") or step.get("separate_zoom"):
        # Pressing a menu item directly would skip the event's target window.
        moment = float(run([str(BIN / "ax"), "keycode", str(copy.pid), "+".join(step["keys"])]).stdout.split()[0])
        result["input"] = "keycode"
        note_own_input()
        return moment
    return copy.keys(step["keys"], post=copy.gpui and step.get("post_gpui", False))


def start_recorder(seconds: float, frames_dir: Path, *targets: Copy | str,
                   until_told: bool = False) -> subprocess.Popen | None:
    """The frame recorder on the copies' windows or on regions (`parity/frames.swift`), once it records. It ends after
    `seconds`, or `until_told` so long after a line on its standard input. The system's capture service can leave a
    start unanswered."""
    for _ in range(2):
        recorder = subprocess.Popen([capture_tool("frames"), str(seconds), str(frames_dir),
                                     *(["--until-told"] if until_told else []),
                                     *[target if isinstance(target, str) else str(target.window)
                                       for target in targets]],
                                    stdin=subprocess.PIPE if until_told else None, stdout=subprocess.PIPE, text=True)
        if select.select([recorder.stdout], [], [], 6)[0] and recorder.stdout.readline().strip() == "START":
            return recorder
        recorder.kill()
        recorder.wait()
    return None


def wait_for_peek_frame(ready: str) -> None:
    """The first complete frame must already be on the display clock before input, even after PNG name rounding."""
    tag, _, timestamp = ready.partition(" ")
    try:
        first = float(timestamp)
    except ValueError as error:
        raise RuntimeError(f"missing first frame timestamp: {ready!r}") from error
    now = time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6
    # Match the recorder's five-second timeout and reject missing or unrelated clocks.
    if tag != "START" or not (first > 0 and abs(now - first) <= 5000):
        raise RuntimeError(f"invalid first frame at uptime {now}: {ready!r}")
    # PNG names round to 0.01 ms. Wait one unit past display and reject a wake within half a unit.
    if now <= first + 0.01:
        pause((first + 0.01 - now) / 1000)
        if time.clock_gettime_ns(time.CLOCK_UPTIME_RAW) / 1e6 <= first + 0.005:
            raise RuntimeError(f"first frame not presented: {ready!r}")


def record_peek(step: dict, copy: Copy, frames_dir: Path, result: dict) -> float:
    x, y, width, height = copy.bounds()
    region = f"app:{copy.pid}:{copy.window}:{x},{y},{width},{height}"
    # Start with a complete frame and keep the entire recording interval after the input, even on a slow AX lookup.
    with subprocess.Popen([capture_tool("frames"), str(step["record"] + 0.3), str(frames_dir), "--after-input", region],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as recorder:
        try:
            wait_for_peek_frame(recorder.stdout.readline().strip())
            sent = peek_input(step, copy, result)
            output, _ = recorder.communicate("\n", timeout=step["record"] + 60)
            if recorder.returncode:
                raise RuntimeError(f"the frame recorder failed: {output.strip()}")
            return sent
        finally:
            if recorder.poll() is None:
                recorder.kill()


def check_peek_scales(step: dict, copy: Copy, result: dict) -> str | None:
    if "zoom" not in step:
        copy.peek_scales = None

    def scale(page: str) -> float:
        answer = run(["node", str(HERE / "cdp.mjs"), str(copy.debugging_port()), page, "scale"], timeout=10)
        value = float(answer.stdout.strip())
        if not math.isfinite(value) or value <= 0:
            raise ValueError(f"invalid scale for {page}: {value}")
        return value

    try:
        tab, card = scale(PEEK_SOURCE), scale(f"peek-zoom.localhost:{PORT}/green.html")
    except (ValueError, RuntimeError, subprocess.SubprocessError) as error:
        return f"could not measure Peek zoom: {error}"
    result[f"{copy.kind}_scale"] = {"tab": tab, "card": card}
    if "zoom" not in step:
        copy.peek_scales = (tab, card)
        return None
    if copy.peek_scales is None:
        return "missing initial Peek scales"
    initial_tab, initial_card = copy.peek_scales
    expected = initial_card * step["zoom"][1] / 100
    if not math.isclose(tab, initial_tab, rel_tol=0.001) or not math.isclose(card, expected, rel_tol=0.001):
        return f"tab/card scales {tab:g}/{card:g}, expected {initial_tab:g}/{expected:g}"
    return None


def peek_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    frames_dir = out / "frames" / name
    shutil.rmtree(frames_dir, ignore_errors=True)
    sent = {}
    for copy in copies:
        if name == "peek-reopened" and (previous := copy.peek_windows.get(step["card_color"])):
            def previous_visible():
                return any(w["window_id"] == previous and w.get("is_on_screen")
                           for w in cua("list_windows", {"pid": copy.pid}).get("windows", []))

            if previous_visible():
                copy.keys(["escape"])
                if not wait_until(lambda: not previous_visible(), 5):
                    result[f"{copy.kind}_problem"] = "the previous Peek card stayed open"
        if step["peek"] == "keys":
            if step.get("front") or FRONT_ALLOWED:
                # `front`: the copy comes to the front first, as a person's keys reach the app in front (a pointer
                # step, as it takes the focus). With the front allowed every key step does, and clicks into the card
                # below: a copy that was active once keys its main window, not the card, when it comes back.
                run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
                     f"{copy.pid})?.activate(options: [])"], check=False)
                pause(0.8)
            if step.get("click_card") or FRONT_ALLOWED:
                # `click_card`: a click in the card's page first, which makes the card the key window, as a person
                # clicks into it before zooming it; a copy brought to the front makes its main window key instead.
                card = next((w for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])
                             if w["window_id"] != copy.window and w.get("is_on_screen")
                             and w.get("title") != "OpenArc Engine Host"
                             and w["bounds"]["width"] > 600 and w["bounds"]["height"] > 400), None)
                if card:
                    b = card["bounds"]
                    click_at(b["x"] + b["width"] / 2, b["y"] + b["height"] / 2 + 60)
                else:
                    result[f"{copy.kind}_problem"] = "no card to click"
        try:
            sent[copy.kind] = record_peek(step, copy, frames_dir, result)
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            result[f"{copy.kind}_problem"] = str(error)
    result["motion"] = analyse_motion(name, frames_dir, copies, sent, out, peek=step)
    result["sent_ms"] = sent
    result.setdefault("input", {"shift_click": "mouseReleased", "press": "AXPress",
                                "keys": "AX key or menu"}[step["peek"]])
    for copy in copies:
        facts = result["motion"][copy.kind]
        problem = facts.get("problem")
        if not problem and ENGINE == "chrome" and step["peek"] == "shift_click" and step.get("card_color"):
            problem = peek_document_problem(facts.get("document", {}))
        if problem:
            result.setdefault(f"{copy.kind}_problem", problem)
            log(f"{name} {copy.kind}: {problem}")
    pause(step.get("settle", 1.0))
    # Whether the card shows: a window of the copy's on screen over the main one, besides its popovers.
    for copy in copies:
        cards = [w["window_id"] for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])
                 if w["window_id"] != copy.window and w.get("is_on_screen") and w.get("title") != "OpenArc Engine Host"
                 and w["bounds"]["width"] > 600 and w["bounds"]["height"] > 400]
        result[f"{copy.kind}_card"] = bool(cards)
        if step.get("no_card") and cards:
            result.setdefault(f"{copy.kind}_problem", f"unexpected Peek window {cards}")
        if color := step.get("card_color"):
            if name in ("peek-open", "peek-origin-open"):
                copy.peek_windows.clear()
            elif step["name"] == "peek-reopened" or step.get("reopen"):
                # Only the closed card's window has ended its lifetime.
                copy.peek_windows.pop(color, None)
            result[f"{copy.kind}_card_windows"] = cards
            if problem := check_peek_card(copy, color, cards, frames_dir / str(copy.window)):
                result.setdefault(f"{copy.kind}_problem", problem)
        if step.get("separate_zoom") and (problem := check_peek_scales(step, copy, result)):
            result.setdefault(f"{copy.kind}_problem", problem)
    shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
    result.update(compare(name, shots["gpui"], out))
    return result


# MARK: - Picture in Picture

# A muted video (video.html) goes to Picture in Picture when the window picks another tab; the page stops it at 0:05
# there, so both copies show the same time and keep their controls up. Each copy's video window and the controls over
# it are captured together; Back to Tab closes the window and shows the video's tab again.
PIP_STEPS: list[dict] = [
    {"name": "pip-video-open", "seeded_profile": True, "keys": ["cmd", "l"], "settle": 0.5},
    {"name": "pip-video", "type": "openarc-parity.localhost:47731/video.html\n", "settle": 3.0},
    # Each copy's video window moves to a place of its own as it opens, clear of the other's and of the pointer, so
    # neither covers the other and neither is under the pointer.
    {"name": "pip-open", "pip": "press", "press": "browser.sidebar.tab.", "label": "Orange", "apart": True,
     "settle": 3.0},
    # The real pointer on the video window, each copy's in front in turn: a key held shrinks (Back to Tab, let go off
    # it); a slow drag moves the window, a fast one throws it into a corner, the bottom right edge resizes it; playing,
    # the controls fade 3 s after the pointer stops.
    {"name": "pip-key-held", "pip": "hold", "pointer": True, "settle": 0.5},
    {"name": "pip-dragged", "pip": "drag", "by": [-260, -160], "pointer": True, "settle": 1.0},
    {"name": "pip-thrown", "pip": "throw", "by": [160, 90], "pointer": True, "settle": 1.5},
    {"name": "pip-resized", "pip": "resize", "by": [-80, -45], "pointer": True, "settle": 1.0},
    {"name": "pip-idle", "pip": "idle", "pointer": True, "settle": 0.2},
    # Playing (Play pressed over accessibility, where the pointer steps have not already played it), the controls
    # fade after 3 s and stay listed: Back to Tab is pressed while they are faded.
    {"name": "pip-faded", "pip": "press_label", "press_label": "Play", "optional": True, "settle": 4.0},
    {"name": "pip-back", "pip": "press_label", "press_label": "Back to Tab", "settle": 2.0},
    {"name": "pip-video-closed", "keys": ["cmd", "w"], "settle": 1.0},
]
SCENARIO.extend(PIP_STEPS)


def pip_windows(copy: Copy) -> list[dict]:
    """The copy's Picture in Picture window and the controls over it at its frame, back to front."""
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    floating = [w for w in found if w.get("is_on_screen") and 0 < w.get("layer", 0) < 100
                and w["bounds"]["width"] >= 200]
    if not floating:
        return []
    video = max(floating, key=lambda w: w["bounds"]["width"] * w["bounds"]["height"])
    return sorted((w for w in floating if w["bounds"] == video["bounds"]), key=lambda w: -w.get("z_index", 0))


def window_move_step(step: dict, copies: tuple[Copy, ...]) -> dict:
    """The real pointer presses a place in each copy's window (`window_move`, points from its top left) and carries it
    `by` points, or double-clicks there (`double_click`), the copy in front: where each window lands is compared, and
    whether it moved is what `moves` says. Each window goes back to its place after."""
    name = step["name"]
    result: dict = {"name": name, "frames": {}}
    ax_, ay_ = step["window_move"]
    for copy in copies:
        copy.place()
        x, y = WINDOW_FRAME[0] + ax_, WINDOW_FRAME[1] + ay_
        # Active and topmost at the press: while the activation settled, a drag's first moves were lost (AppKit's
        # window moved -8, 24 of a -60, 30 drag; GPUI's 47, 38 of 50, 40).
        if not front_at(copy, (x, y)):
            result[f"{copy.kind}_problem"] = f"not in front at {(x, y)}"
        pause(0.3)
        if step.get("double_click"):
            clicks = ("import CoreGraphics; import Foundation\n"
                      "func post(_ t: CGEventType, _ n: Int64) { let e = CGEvent(mouseEventSource: nil, mouseType: t, "
                      f"mouseCursorPosition: CGPoint(x: {x}, y: {y}), mouseButton: .left); "
                      "e?.setIntegerValueField(.mouseEventClickState, value: n); e?.post(tap: .cghidEventTap); "
                      "usleep(40000) }\n"
                      "post(.mouseMoved, 0); usleep(300000)\n"
                      "post(.leftMouseDown, 1); post(.leftMouseUp, 1); post(.leftMouseDown, 2); post(.leftMouseUp, 2)\n")
            run(["/usr/bin/swift", "-e", clicks], check=False)
            note_own_input()
        else:
            bx, by = step["by"]
            pointer_path([(x, y)] + [(x + bx * i / 30, y + by * i / 30) for i in range(1, 31)], hold=0.2)
        pause(step.get("settle", 1.5))
        frame = copy.bounds()
        result["frames"][copy.kind] = list(frame)
        if step.get("double_click") and frame != WINDOW_FRAME:
            # Zoomed back by the same double click on the same place of the window.
            zoomed_x, zoomed_y = frame[0] + ax_, frame[1] + ay_
            run(["/usr/bin/swift", "-e", clicks.replace(f"CGPoint(x: {x}, y: {y})",
                                                       f"CGPoint(x: {zoomed_x}, y: {zoomed_y})")], check=False)
            note_own_input()
            pause(1.5)
        move_pointer(WINDOW_FRAME[0] + 900, WINDOW_FRAME[1] + 300)
        copy.place()
    frames = result["frames"]
    moved = {kind: tuple(frame) != WINDOW_FRAME for kind, frame in frames.items()}
    result["moved"] = moved
    same = reference(step["name"], "frames", frames.get("gpui")) == plain(frames.get("gpui"))
    result["differs"] = 0.0 if same and moved.get("gpui") == step.get("moves", True) else 1.0
    return result


def pointer_path(points: list[tuple], hold: float = 0.0) -> None:
    """The real pointer presses at the first point, passes the others 16 ms apart, rests `hold` seconds and lets go
    at the last."""
    lines = ["import CoreGraphics; import Foundation",
             "func post(_ t: CGEventType, _ x: Double, _ y: Double) { CGEvent(mouseEventSource: nil, mouseType: t, "
             "mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap); "
             "usleep(16000) }"]
    (x, y), rest = points[0], points[1:]
    lines.append(f"post(.mouseMoved, {x}, {y}); usleep(200000); post(.leftMouseDown, {x}, {y})")
    lines += [f"post(.leftMouseDragged, {px_}, {py_})" for px_, py_ in rest]
    lines.append(f"usleep({int(hold * 1e6)})")
    lx, ly = points[-1]
    lines.append(f"post(.leftMouseUp, {lx}, {ly})")
    run(["/usr/bin/swift", "-e", "\n".join(lines)], check=False)
    note_own_input()


def pointer_location() -> tuple[float, float]:
    """Where the pointer is, in points from the primary screen's top left."""
    output = run(["/usr/bin/swift", "-e", "import CoreGraphics; let p = CGEvent(source: nil)?.location ?? .zero; "
                  "print(p.x, p.y)"], check=False).stdout.split()
    return (float(output[0]), float(output[1])) if len(output) == 2 else (-1.0, -1.0)


def compose_pip(copy: Copy, path: Path) -> Path | None:
    """The copy's video window and the clear window over it, composed as the screen shows them."""
    windows = pip_windows(copy)
    if not windows:
        return None
    picture = None
    for index, window in enumerate(windows):
        layer_path = path.with_suffix(f".layer{index}.png")
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(layer_path)])
        layer = Image.open(layer_path).convert("RGBA")
        picture = layer if picture is None else Image.alpha_composite(picture, layer.resize(picture.size))
    picture.convert("RGB").save(path)
    return path


def pip_pointer(step: dict, copy: Copy, out: Path, result: dict) -> None:
    """One copy's video window takes the real pointer, the copy and its windows in front (`ax raiseall`)."""
    windows = pip_windows(copy)
    if not windows:
        result[f"{copy.kind}_problem"] = "no video window"
        return
    b = windows[0]["bounds"]
    left, top, width, height = b["x"], b["y"], b["width"], b["height"]
    run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
         f"{copy.pid})?.activate(options: [])"], check=False)
    pause(0.5)
    run([str(BIN / "ax"), "raiseall", str(copy.pid)], check=False)
    pause(0.5)
    kind = step["pip"]
    # Off the controls: a fifth in from the left, at mid height.
    grip = (left + width * 0.12, top + height * 0.5)
    if kind == "hold":
        # Back to Tab's key, its first 28 pt: held, captured shrunk, then carried off it to let go there.
        key = (left + 16 + 14, top + 16 + 14)
        script = ("import CoreGraphics; import Foundation\n"
                  "func post(_ t: CGEventType, _ x: Double, _ y: Double) { CGEvent(mouseEventSource: nil, mouseType: t, "
                  "mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.post(tap: .cghidEventTap) }\n"
                  f"post(.mouseMoved, {key[0]}, {key[1]}); usleep(300000); post(.leftMouseDown, {key[0]}, {key[1]})\n")
        run(["/usr/bin/swift", "-e", script], check=False)
        note_own_input()
        pause(0.6)
        result[f"{copy.kind}_held"] = str(compose_pip(copy, out / f"{step['name']}.{copy.kind}.png"))
        off = (left + width * 0.5, top + height * 0.72)
        pointer_path([key, ((key[0] + off[0]) / 2, (key[1] + off[1]) / 2), off])
    elif kind in ("drag", "throw"):
        dx, dy = step["by"]
        count = 40 if kind == "drag" else 6
        points = [(grip[0] + dx * i / count, grip[1] + dy * i / count) for i in range(count + 1)]
        pointer_path(points, hold=0.4 if kind == "drag" else 0.0)
    elif kind == "resize":
        dx, dy = step["by"]
        corner = (left + width - 3, top + height - 3)
        points = [(corner[0] + dx * i / 30, corner[1] + dy * i / 30) for i in range(31)]
        pointer_path(points, hold=0.3)
    elif kind == "idle":
        # Play (the key in the middle), the pointer resting off the controls, then 3.6 s without a move.
        center = (left + width / 2, top + height / 2)
        pointer_path([center])
        move_pointer(*grip)
        pause(0.3)
        result[f"{copy.kind}_shown"] = str(compose_pip(copy, out / f"{step['name']}-shown.{copy.kind}.png"))
        pause(3.6)
    # The pointer leaves the video window, so its hover ends alike in both.
    if kind != "idle":
        move_pointer(left + width + 400, top + height / 2)
    pause(0.3)


def pip_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    # Each copy's video window as it shows the same moment after its own pointer action, wherever it lies: the copies
    # take the pointer in turn, and the controls fade a while after it leaves.
    captured: dict = {}
    for copy in copies:
        if step["pip"] in ("hold", "drag", "throw", "resize", "idle"):
            pip_pointer(step, copy, out, result)
            if step["pip"] in ("drag", "throw", "resize"):
                pause(step.get("settle", 1.0))
                captured[copy.kind] = (compose_pip(copy, out / f"{name}.{copy.kind}.png"), pip_windows(copy))
        elif step["pip"] == "press_label":
            # GPUI builds a new window's accessibility tree once a client asks for it, and a press before then has
            # nowhere to go: the tree is read first.
            run([str(BIN / "ax"), "list", str(copy.pid), "browser.picture-in-picture"], check=False)
            pressed = wait_until(lambda: run([str(BIN / "ax"), "presslabel", str(copy.pid), step["press_label"]],
                                             check=False).returncode == 0, 5, 0.5)
            note_own_input()
            if not pressed and not step.get("optional"):
                result[f"{copy.kind}_problem"] = f"no button {step['press_label']!r}"
        else:
            problem = act(step, copy)
            if problem:
                result[f"{copy.kind}_problem"] = problem
            if step.get("apart") and DISPLAY[0] is None:
                # Without the run's own display: the video window, behind its controls' clear window, which follows
                # it, moved to a place of its own, a window's width and 40 pt apart, and both clear of the pointer.
                # On the run's display each copy opens it there (`OPENARC_PARITY_FLOATING_SLOT`), without a jump.
                windows = wait_until(lambda: pip_windows(copy), 10, 0.3) or []
                if windows:
                    b = windows[-1]["bounds"]
                    pointer = pointer_location()
                    step_x = b["width"] + 40
                    places = [b["x"] - step_x * n for n in range(1, 6)]
                    free = [x for x in places if not (x <= pointer[0] <= x + b["width"]
                                                      and b["y"] <= pointer[1] <= b["y"] + b["height"])]
                    x = free[1 if copy.gpui else 0]
                    cua("set_window_frame", {"pid": copy.pid, "window_id": windows[-1]["window_id"], "x": x,
                                             "y": b["y"], "width": b["width"], "height": b["height"]})
                    pause(0.5)
    if not captured:
        pause(step.get("settle", 1.0))
    shots: dict = {}
    for copy in copies:
        windows = captured[copy.kind][1] if copy.kind in captured else pip_windows(copy)
        result[f"{copy.kind}_pip"] = ([round(windows[0]["bounds"][key]) for key in ("x", "y", "width", "height")]
                                      if windows else None)
        if name == "pip-back":
            state = json.loads(copy.control("state"))
            if windows or not state["url"].endswith("/video.html"):
                result[f"{copy.kind}_problem"] = "Back to Tab did not close the video window and restore its page"
        elif not windows:
            result[f"{copy.kind}_problem"] = "missing video window"
        if copy.kind in captured:
            if captured[copy.kind][0]:
                shots[copy.kind] = captured[copy.kind][0]
            continue
        if step["pip"] == "hold":
            # Captured while the key was held.
            if result.get(f"{copy.kind}_held"):
                shots[copy.kind] = Path(result[f"{copy.kind}_held"])
            continue
        if not windows:
            continue
        # The video and the clear window over it, composed as the screen shows them.
        picture = None
        for index, window in enumerate(windows):
            path = out / f"{name}.{copy.kind}.layer{index}.png"
            run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(path)])
            layer = Image.open(path).convert("RGBA")
            picture = layer if picture is None else Image.alpha_composite(picture, layer.resize(picture.size))
        path = out / f"{name}.{copy.kind}.png"
        picture.convert("RGB").save(path)
        shots[copy.kind] = path
        if step["pip"] == "idle":
            # The controls' clear window: the share of its pixels still drawn once the controls have faded.
            overlay = Image.open(out / f"{name}.{copy.kind}.layer0.png").convert("RGBA").getchannel("A")
            drawn = sum(1 for alpha in overlay.getdata() if alpha > 26)
            result[f"{copy.kind}_controls_drawn"] = round(drawn / max(overlay.width * overlay.height, 1), 4)
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    elif shots:
        result["differs"] = 1.0
    main = {copy.kind: copy.capture(out / f"{name}-window.{copy.kind}.png") for copy in copies}
    result["window"] = compare(f"{name}-window", main["gpui"], out)
    result.setdefault("differs", result["window"]["differs"])
    return result


def tray_tooltip_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """The real pointer rests on the Library button, which shows the downloads tray, then on the file's row: the
    screen around the row is captured once its tooltip has shown."""
    name = step["name"]
    result: dict = {"name": name}
    found = [e["frame"] for e in copies[-1].elements("browser.sidebar.library") if e["id"] == "browser.sidebar.library"]
    x, y, width, height = found[0] if found else [WINDOW_FRAME[0] + 10, WINDOW_FRAME[1] + 778, 28, 28]
    row: list | None = None
    for copy in reversed(copies):
        run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
             f"{copy.pid})?.activate(options: [])"], check=False)
        pause(1.0)
        move_pointer(x + width / 2 - 2, y + height / 2)
        pause(0.1)
        move_pointer(x + width / 2, y + height / 2)
        pause(1.0)
        rows = [e for e in copy.elements("browser.sidebar.downloads-tray.") if e["label"] == step["tray_tooltip"]]
        row = rows[0]["frame"] if rows else row
        if row is None:
            result[f"{copy.kind}_problem"] = "no row"
            continue
        rx, ry, rw, rh = row
        # Straight up from the button to the row, then along it to its middle, staying over the tray.
        # Keep the movement continuous. Starting Swift for each point can trigger a tooltip
        # on a row along the way, which suppresses the next row's tooltip.
        run(["/usr/bin/swift", "-e", f"""
            import CoreGraphics
            import Foundation
            let start = CGPoint(x: {x + width / 2}, y: {y + height / 2})
            let end = CGPoint(x: {rx + rw / 2}, y: {ry + rh / 2})
            let corner = CGPoint(x: start.x, y: end.y)
            for (a, b) in [(start, corner), (corner, end)] {{
                for i in 1...10 {{
                    let t = CGFloat(i) / 10
                    let point = CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t)
                    CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point,
                            mouseButton: .left)?.post(tap: .cghidEventTap)
                    usleep(30000)
                }}
            }}
        """])
        note_own_input()
        pause(step.get("wait", 2.2))
        capture_region(copy, rx, ry, rw + 260, rh + 50, out / f"{name}.{copy.kind}.png")
        park_pointer()
        pause(0.8)
    if all((out / f"{name}.{copy.kind}.png").exists() for copy in copies):
        result.update(compare(name, out / f"{name}.gpui.png", out))
    else:
        result["differs"] = 1.0
    return result


def capture_region(copy: Copy, x: float, y: float, width: float, height: float, path: Path) -> None:
    """A part of the screen with only the copy's windows in it (`parity/shot.swift`): a tooltip or a tray beside its
    window, without what other apps show around it, which differs between the two captures."""
    region = [str(round(value)) for value in (x, y, width, height)]
    if run([capture_tool("shot"), str(path), str(copy.pid), *region], check=False).returncode:
        run(["/usr/sbin/screencapture", "-x", f"-R{','.join(region)}", str(path)])


def capture_with_tooltip(copy: Copy, path: Path) -> None:
    """The screen over the copy's window, in front, and a little below it, with the Library button's tooltip: GPUI's
    tooltip is a window of its own, which a capture of the browser window leaves out."""
    x, y, width, height = copy.bounds()
    capture_region(copy, x, y, width, height + 30, path)


def viewer_window(copy: Copy) -> dict | None:
    """The copy's file viewer: its window over the whole browser window, the engine's host window aside."""
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    main = next((w for w in found if w["window_id"] == copy.window), None)
    if main is None:
        return None
    mb = main["bounds"]
    for window in found:
        b = window["bounds"]
        if window["window_id"] != copy.window and window.get("is_on_screen") and window.get("title") != \
                "OpenArc Engine Host" and abs(b["x"] - mb["x"]) < 2 and abs(b["y"] - mb["y"]) < 2 \
                and abs(b["width"] - mb["width"]) < 2:
            return window
    return None


def capture_with_viewer(copy: Copy, path: Path) -> Path:
    """The copy's window with its file viewer over it, as the screen shows them."""
    copy.capture(path)
    viewer = viewer_window(copy)
    if viewer is None:
        return path
    layer = path.with_suffix(".viewer.png")
    run(["/usr/sbin/screencapture", "-x", "-o", f"-l{viewer['window_id']}", str(layer)])
    base = Image.open(path).convert("RGBA")
    over = Image.open(layer).convert("RGBA").resize(base.size)
    Image.alpha_composite(base, over).save(path)
    layer.unlink(missing_ok=True)
    return path


def download_open_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """A finished download clicked in the Library (`download_open`, pressed by its row's label): `expect: system` asks
    the system to open it, which the run's log takes instead (`OPENARC_SYSTEM_OPEN_LOG`); `expect: viewer` shows it in
    the file viewer over the window. `download_viewer_close` closes the viewer with Escape. `download_space` rests on
    the file's row and presses Space: Quick Look shows it. Both windows are captured with the viewer or the preview."""
    name = step["name"]
    result: dict = {"name": name}
    shots = {}
    for copy in copies:
        log_file = copy.system_open_log()
        log_file.write_text("")
        if "download_open" in step:
            label = step["download_open"]
            pressed = wait_until(lambda: run([str(BIN / "ax"), "presslabel", str(copy.pid), label],
                                             check=False).returncode == 0, 5, 0.5)
            note_own_input()
            if not pressed:
                result[f"{copy.kind}_problem"] = f"no row {label!r}"
                continue
            pause(step.get("settle", 1.5))
            opened = [line for line in log_file.read_text().splitlines() if line.endswith("/" + label)]
            viewer = viewer_window(copy)
            result[f"{copy.kind}_system_open"] = opened
            result[f"{copy.kind}_viewer"] = viewer is not None
            if copy.gpui:
                result["gpui_viewer_state"] = copy.control("file-viewer")
            if step["expect"] == "system" and (not opened or viewer is not None):
                result[f"{copy.kind}_problem"] = f"{label} did not go to the system's app"
            if step["expect"] == "viewer" and (opened or viewer is None):
                result[f"{copy.kind}_problem"] = f"{label} did not open in the viewer"
            shots[copy.kind] = capture_with_viewer(copy, out / f"{name}.{copy.kind}.png")
            if step.get("close_after_capture") and viewer is not None:
                if not result.get("gpui_viewer_state", "").startswith(f"shown {label} "):
                    result[f"{copy.kind}_problem"] = f"the viewer did not show {label}"
                copy.keys(["escape"], post=True)
                if not wait_until(lambda: viewer_window(copy) is None, 5, 0.3):
                    result[f"{copy.kind}_problem"] = "the viewer stayed open"
        elif "download_viewer_close" in step:
            copy.keys(["escape"], post=True)
            pause(step.get("settle", 1.0))
            if viewer_window(copy) is not None:
                result[f"{copy.kind}_problem"] = "the viewer stayed"
            shots[copy.kind] = capture_with_viewer(copy, out / f"{name}.{copy.kind}.png")
        else:
            label = step["download_space"]
            if copy.gpui and not POINTER_RUN[0]:
                armed = copy.control(f"download-hover {label}")
                result["gpui_armed"] = armed
            elif POINTER_RUN[0]:
                # AppKit's rows take the pointer in the active window only; with the real pointer both copies rest it
                # on the row.
                run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
                     f"{copy.pid})?.activate(options: [])"], check=False)
                pause(1.0)
                # AppKit's download rows list no identifier: the GPUI copy lends the row's frame, as both lay out
                # alike.
                rows = [e for c in (copy, copies[-1]) for e in c.elements("browser.library.")
                        if e["label"].startswith(label) and e["frame"]]
                result[f"{copy.kind}_row"] = rows[0]["frame"] if rows else None
                if rows:
                    x, y, width, height = rows[0]["frame"]
                    move_pointer(x + width / 2 - 20, y + height / 2)
                    pause(0.1)
                    move_pointer(x + width / 2, y + height / 2)
                    pause(0.8)
            else:
                result["row_skipped"] = "Space on a hovered row needs the real pointer (--pointer)"
                continue
            copy.keys(["space"], post=True)
            pause(step.get("settle", 2.0))
            popup = copy.popup()
            result[f"{copy.kind}_preview"] = popup is not None
            if popup is None:
                result[f"{copy.kind}_problem"] = "Space showed no preview"
                continue
            path = out / f"{name}.{copy.kind}.png"
            run(["/usr/sbin/screencapture", "-x", "-o", f"-l{popup['window_id']}", str(path)])
            shots[copy.kind] = path
            copy.keys(["escape"], post=True)
            if copy.gpui and not POINTER_RUN[0]:
                copy.control("download-unhover")
            pause(0.8)
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0 if not result.get("row_skipped") else 0.0
    return result


def tray_remove_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """The real pointer rests on the Library button, which shows the downloads tray; the tray's row of the file then
    takes a right click and its menu's Remove from List, the pointer still on the button. Both trays are captured
    before and after, and both menus read."""
    name = step["name"]
    result: dict = {"name": name}
    # The button sits at the dock's leading end in both windows; other identifiers start with its own.
    found = [e["frame"] for e in copies[-1].elements("browser.sidebar.library") if e["id"] == "browser.sidebar.library"]
    x, y, width, height = found[0] if found else [WINDOW_FRAME[0] + 10, WINDOW_FRAME[1] + 778, 28, 28]
    result["button"] = [x, y, width, height]
    menus = {}
    # GPUI's tray rows are listed over accessibility, AppKit's are not: the GPUI copy goes first and lends AppKit
    # the row's frame, as both lay out alike.
    row: list | None = None
    for copy in reversed(copies):
        run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
             f"{copy.pid})?.activate(options: [])"], check=False)
        pause(1.0)
        move_pointer(x + width / 2 - 2, y + height / 2)
        pause(0.1)
        move_pointer(x + width / 2, y + height / 2)
        pause(1.0)
        capture_with_tooltip(copy, out / f"{name}-shown.{copy.kind}.png")
        rows = [e for e in copy.elements("browser.sidebar.downloads-tray.") if e["label"] == step["tray_remove"]]
        row = rows[0]["frame"] if rows else row
        menus[copy.kind] = menu_items({"menu": "browser.sidebar.downloads-tray.", "label": step["tray_remove"],
                                       "right_click": True, "choose": "Remove from List"}, copy, row)
        pause(step.get("settle", 1.0))
        capture_with_tooltip(copy, out / f"{name}.{copy.kind}.png")
        park_pointer()
        pause(0.8)
    result["menu"] = menus
    shown = compare(f"{name}-shown", out / f"{name}-shown.gpui.png", out)
    result["shown"] = shown
    result.update(compare(name, out / f"{name}.gpui.png", out))
    return result


# Settings that change the browser window, set as a person sets them. View ▸ Move Sidebar to the Right puts the
# sidebar at the window's right edge, mirroring its header (both interfaces read Settings ▸ General ▸ Sidebar Position
# as they lay out); hidden and shown there; and back to the left.
SIDEBAR_SIDE_STEPS: list[dict] = [
    {"name": "sidebar-right", "menubar_press": "View > Move Sidebar to the Right",
     "gpui_action": "openarc::ToggleSidebarPosition", "capture": "window", "settle": 1.5},
    {"name": "sidebar-right-hidden", "keys": ["cmd", "s"], "settle": 1.5},
    {"name": "sidebar-right-shown", "keys": ["cmd", "s"], "settle": 1.5},
    {"name": "sidebar-left", "menubar_press": "View > Move Sidebar to the Left",
     "gpui_action": "openarc::ToggleSidebarPosition", "capture": "window", "settle": 1.5},
]
SCENARIO.extend(SIDEBAR_SIDE_STEPS)

# The same page opens two different fields. Clicking its address edits it in place, while the keyboard
# shortcut and New Tab open a centered bar. Run these on a fresh fixture so each address is available.
def check_download_row(step: dict, copies: tuple[Copy, ...], result: dict) -> None:
    """Two empty lists look identical. Check both the saved path and the visible row."""
    if filename := step.get("download_row"):
        for copy in copies:
            profile = SUPPORT / f"CEF-{copy.launched_suffix}" / "Default"
            source = next(other for other in copies if other.suffix == copy.launched_suffix)
            try:
                items = json.loads((profile / "OpenArc Downloads.json").read_bytes())
                row = items[0]
                if row["state"] != "completed" or row["fullPath"] != str(source.downloads() / filename):
                    result[f"{copy.kind}_history_problem"] = "unexpected first download"
            except (OSError, ValueError, IndexError, TypeError, KeyError) as error:
                result[f"{copy.kind}_history_problem"] = str(error)
            if run([str(BIN / "ax"), "haslabel", str(copy.pid), filename], check=False).returncode:
                result[f"{copy.kind}_row_problem"] = f"missing download row {filename}"


def address_editor_open(copy: Copy) -> bool:
    return any(e["id"] in ("browser.command.query", "browser.command.current-page-query")
               for e in copy.elements("browser.command."))


def address_pane_titles(copy: Copy) -> list[str]:
    prefix = "browser.sidebar.split-member."
    return sorted(e["label"] for e in copy.elements(prefix) if not e["id"].startswith(prefix + "close."))


def check_address_field(step: dict, copies: tuple[Copy, ...], result: dict) -> None:
    if step.get("split_window_controls"):
        # Preserve duplicates so that two sets of window buttons fail just like a missing set.
        prefix = "browser.window.control."
        for copy in copies:
            found = sorted(e["id"] for e in copy.elements(prefix))
            result[f"{copy.kind}_window_controls"] = found
            if found != [prefix + str(i) for i in range(3)]:
                result[f"{copy.kind}_window_controls_problem"] = f"expected one set of window buttons, found {found}"
    if "sidebar_ax" in step:
        for copy in copies:
            ids = {e["id"] for e in copy.elements("browser.")}
            controls = {"browser.sidebar.url", "browser.sidebar.new-tab"}
            found = sorted(ids & controls)
            result[f"{copy.kind}_sidebar_controls"] = found
            if not ids:
                result[f"{copy.kind}_sidebar_problem"] = "empty accessibility tree"
            elif found != (sorted(controls) if step["sidebar_ax"] else []):
                result[f"{copy.kind}_sidebar_problem"] = f"unexpected sidebar controls: {found}"
    if field := step.get("address_field"):
        for copy in copies:
            matches = [e for e in copy.elements(field) if e["id"] == field]
            if len(matches) != 1:
                result[f"{copy.kind}_field_problem"] = f"expected one {field}, found {len(matches)}"
                continue
            x, y, w, h = matches[0]["frame"]
            left, top, *_ = copy.bounds()
            result[f"{copy.kind}_field"] = [x - left, y - top, w, h]
        if "gpui_field" in result:
            # Where the field stood in the accepted run, to a point.
            stored = reference(step["name"], "field", result["gpui_field"])
            delta = [abs(a - b) for a, b in zip(stored, result["gpui_field"])]
            if any(d > 1 for d in delta):
                result["placement_problem"] = f"address field frame moved by {delta} pt"
    if step.get("address_closed"):
        for copy in copies:
            if address_editor_open(copy):
                result[f"{copy.kind}_field_problem"] = "address field still visible after Escape"
    if before := step.get("address_page_key"):
        for copy in copies:
            titles = address_pane_titles(copy)
            result[f"{copy.kind}_pane_titles"] = titles
            if titles != ["Address Blue", before + " B"]:
                result[f"{copy.kind}_page_key_problem"] = "only the new split pane should receive B after Escape"


def address_steps(location: str, address: str | None) -> list[dict]:
    triggers = [
        ("location", {"keys": ["cmd", "l"]}),
        ("new", {"keys": ["cmd", "t"]}),
    ]
    if address:
        triggers.insert(0, ("click", {"press": address}))
        triggers.append(("button", {"press": "browser.sidebar.new-tab"}))
    steps = []
    for action, trigger in triggers:
        name = f"address-{location}-{action}"
        query = "current-page-query" if action == "click" else "query"
        steps.append({"name": name, **trigger, "settle": 0.6, "address_field": f"browser.command.{query}"})
        steps.append({"name": name + "-closed", "keys": ["escape"], "address_closed": True, "settle": 0.4})
    return steps


ADDRESS_STEPS = [
    *address_steps("left", "browser.sidebar.url"),
    {**SIDEBAR_SIDE_STEPS[0], "name": "address-move-right"},
    *address_steps("right", "browser.sidebar.url"),
    {**SIDEBAR_SIDE_STEPS[-1], "name": "address-move-left"},
    {"name": "address-show-toolbar", "menubar_press": "View > Show Toolbar",
     "gpui_action": "openarc::ToggleSiteToolbar", "capture": "window", "settle": 1.0},
    *address_steps("toolbar", "browser.site-toolbar.url"),
    {"name": "address-hide-toolbar", "menubar_press": "View > Hide Toolbar",
     "gpui_action": "openarc::ToggleSiteToolbar", "capture": "window", "settle": 1.0},
    {"name": "address-hide-sidebar", "keys": ["cmd", "s"], "settle": 1.5},
    *address_steps("hidden", None),
    {"name": "address-show-sidebar", "keys": ["cmd", "s"], "settle": 1.5},
    {"name": "address-edit", "press": "browser.sidebar.url", "settle": 0.6},
    {"name": "address-submit", "type": f"http://{HOST}:{PORT}/address-blue.html\n", "settle": 1.5},
    {"name": "address-library", "menubar_press": "Window > Open Library…", "gpui_action": "openarc::ViewLibrary",
     "capture": "window", "settle": 1.2},
    {"name": "address-split", "menubar_press": "View > Add Split View", "gpui_action": "openarc::AddSplitView",
     "address_field": "browser.command.query", "capture": "window", "settle": 1.2},
    {"name": "address-split-submit", "type": f"http://{HOST}:{PORT}/address-orange.html\n", "settle": 2.0},
    {"name": "address-split-click", "press": "browser.sidebar.url",
     "address_field": "browser.command.current-page-query", "settle": 0.6},
    {"name": "address-split-closed", "keys": ["escape"], "address_closed": True, "settle": 0.4},
    {"name": "address-split-page-key", "keys": ["b"], "post": True, "address_page_key": "Address Orange", "settle": 0.7},
    # A click used to give the window root the keyboard. Reopen with the shortcut so both panes' titles
    # are accessible again, without clicking a page or selecting a tab to restore focus.
    {"name": "address-split-toggle", "press": "browser.sidebar.toggle", "sidebar_ax": False,
     "split_window_controls": True, "settle": 1.5},
    *address_steps("split-hidden", None),
    {"name": "address-split-reveal", "keys": ["cmd", "s"], "sidebar_ax": True,
     "split_window_controls": True, "settle": 1.5},
    {"name": "address-split-toggle-key", "keys": ["b"], "post": True, "address_page_key": "Address Orange B",
     "settle": 0.7},
    # None of the three Library buttons should take keyboard focus away from the selected pane.
    {"name": "address-split-library", "press": "browser.sidebar.library",
     "split_window_controls": True, "settle": 1.2},
    {"name": "address-split-downloads", "press": "browser.library.section.downloads",
     "split_window_controls": True, "settle": 1.0},
    {"name": "address-split-back", "press": "browser.library.back", "sidebar_ax": True,
     "split_window_controls": True, "settle": 1.2},
    {"name": "address-split-library-key", "keys": ["b"], "post": True, "address_page_key": "Address Orange B B",
     "settle": 0.7},
]
SCENARIO.extend({**step, "by_name": True} for step in ADDRESS_STEPS)

# A shortcut recorded in Settings ▸ Shortcuts (both interfaces store the same overrides, written here before the
# copies start): ⌃⌘S toggles the sidebar and ⌘S no longer does. They run only when named, as the override would change
# the other steps' keys.
RECORDED_SHORTCUT = {"toggleSidebar": {"keyEquivalent": "s", "modifiersRawValue": 1 << 20 | 1 << 18}}
SHORTCUT_STEPS: list[dict] = [
    {"name": name, "keys": keys, "settle": 1.5, "shortcut_overrides": RECORDED_SHORTCUT}
    for name, keys in (("shortcut-old-key", ["cmd", "s"]), ("shortcut-recorded", ["ctrl", "cmd", "s"]),
                       ("shortcut-recorded-back", ["ctrl", "cmd", "s"]))
]
SCENARIO.extend(SHORTCUT_STEPS)
# A userscript from the config folder: on the fixture's pages it writes a line over the page as the document starts
# (run only when named). Reload brings it to the page shown.
USERSCRIPT = """// ==UserScript==
// @name        Parity banner
// @match       http://openarc-parity.localhost:47731/*
// @run-at      document-end
// ==/UserScript==
const banner = document.createElement("div");
banner.textContent = "Userscript ran";
banner.style.cssText = "position:fixed;left:0;right:0;top:0;padding:24px;font:600 32px -apple-system;" +
  "background:#222;color:#fff;text-align:center";
document.body.append(banner);
"""
SCENARIO.append({"name": "userscript", "keys": ["cmd", "r"], "settle": 2.5, "userscript": USERSCRIPT})
# An interface theme from the config folder (Settings ▸ General ▸ Theme): its colors over the chrome's (run only
# when named).
INTERFACE_THEME = {
    "dark": {"solidBackground": "#2E3440", "sidebarRowText": "#ECEFF4", "rowSelected": "rgba(136,192,208,0.3)",
             "currentURLRow": "#3B4252", "sidebarDimText": "#88C0D0", "contentBackground": "#ECEFF4"},
    "light": {"solidBackground": "#D8DEE9", "sidebarRowText": "#2E3440", "rowSelected": "rgba(94,129,172,0.3)",
              "currentURLRow": "#E5E9F0", "sidebarDimText": "#5E81AC"},
}
SCENARIO.append({"name": "interface-theme", "settle": 1.0, "interface_theme": INTERFACE_THEME})
# Export Data (Settings ▸ Advanced; run by name, with --pointer): the real pointer scrolls to the button and clicks
# it, the save panel shows with OpenArc-session.json, and Cancel closes it. (Save would write into Documents, where
# both panels start: Go to Folder typed into the panel did not reach it.)
EXPORT_DATA_STEPS: list[dict] = [
    {"name": "export-data-pane", "settings": "Advanced", "settle": 1.5},
    {"name": "export-data", "settings": "Advanced", "settings_press": "browser.settings.export-data",
     "settings_pointer": True, "settings_scroll": 20, "pointer": True, "sheet_width": 2000, "settle": 1.5,
     "answer": "Cancel"},
    # The same in the background: the button pressed over accessibility, the save sheet on Settings cancelled.
    {"name": "export-data-sheet", "settings": "Advanced", "settings_press": "browser.settings.export-data",
     "settings_scroll": 20, "sheet_width": 2000, "settle": 1.5, "answer": "Cancel"},
]
SCENARIO.extend(EXPORT_DATA_STEPS)
# A theme's type, sizes and hidden parts (run only by name, alone: one theme per run): Avenir Next row titles at
# 15 pt times 1.1, 30 pt rows 2 pt apart with 6 pt corners, a 260 pt sidebar, and no navigation buttons, Spaces or
# Library buttons.
INTERFACE_THEME_LAYOUT = {
    "type": {"family": "Avenir Next", "scale": 1.1, "rowSize": 15},
    "metrics": {"rowHeight": 30, "rowSpacing": 2, "rowRadius": 6, "sidebarWidth": 260},
    "layout": {"hide": ["navigationButtons", "spaces", "library"]},
}
SCENARIO.append({"name": "interface-theme-layout", "settle": 1.0, "interface_theme": INTERFACE_THEME_LAYOUT})
# A theme's icons (run only by name, alone): the sidebar button, Reload and New Tab drawn with other symbols.
INTERFACE_THEME_ICONS = {
    "icons": {"sidebar.left": "sidebar.right", "arrow.clockwise": "arrow.triangle.2.circlepath",
              "plus": "plus.circle"},
}
SCENARIO.append({"name": "interface-theme-icons", "settle": 1.0, "interface_theme": INTERFACE_THEME_ICONS})
# The smoke test's plugin in both copies' config folders (run only when named): approved in the consent panel, then
# its toast, its view's panel, its command bar rows, its toolbar button beside the address, its tab menu item and its
# theme; turned off at the end, which takes all of it away.
PLUGIN_FIXTURE = ROOT / "script" / "smoke_test" / "fixtures" / "plugins" / "example"
PLUGIN_STEPS: list[dict] = [
    {"name": "plugin-consent", "plugin": "consent", "settle": 1.0},
    {"name": "plugin-toast", "plugin": "run", "args": ["hello"], "settle": 0.6},
    {"name": "plugin-command-bar", "keys": ["cmd", "t"], "settle": 0.8, "plugin_fixture": True},
    {"name": "plugin-command-rows", "type": "Smoke Example", "settle": 1.0, "plugin_fixture": True},
    {"name": "plugin-command-closed", "keys": ["escape"], "settle": 0.6, "plugin_fixture": True},
    {"name": "plugin-view", "plugin": "view", "args": ["tabs"], "settle": 1.5},
    {"name": "plugin-toolbar", "hover": "browser.sidebar.url", "inside": 60, "wait": 0.8, "capture_beside": (60, 60),
     "plugin_fixture": True, "pointer": True},
    {"name": "plugin-tab-menu", "menu": "browser.sidebar.tab.", "label": "Orange", "plugin_fixture": True,
     "pointer": True},
    # Settings ▸ Plugins: its switch pressed twice in the background window, off and on again, goes by what
    # the plugin is, not by what a covered window last drew.
    {"name": "plugin-settings-off-on", "plugin": "settings", "presses": 2, "settle": 1.0},
    {"name": "plugin-theme", "plugin": "theme", "theme": "plugin:example/ember", "settle": 1.5},
    {"name": "plugin-off", "plugin": "disable", "settle": 1.5},
]
SCENARIO.extend(PLUGIN_STEPS)


# MARK: - Settings

# The Settings window, pane by pane, as it opens over the browser window: OpenArc ▸ Settings… in AppKit (the copy's
# menus take a press over accessibility), the same action through the control file in the GPUI copy. Each step shows
# a pane through its sidebar row and captures the window. They run last: the Settings window stays open, and other
# steps count windows of its size as browser windows. Profiles reads the copy's own keychain items, kept apart from
# the person's by the runtime suffix.
SETTINGS_PANES = ["Accounts", "General", "Appearance", "Tabs", "Search", "Links", "Profiles", "Passwords", "Privacy", "Max",
                  "Chat", "Plugins", "Shortcuts", "Advanced"]
SETTINGS_STEPS: list[dict] = [
    {"name": f"settings-{pane.lower()}", "settings": pane, "settle": 1.5} for pane in SETTINGS_PANES
]
# Passwords lists made-up sign-ins kept for the step alone: two on the fixture pages' site, whose icon the profile
# recorded as the pages showed it, and one on a site that has none, which shows the globe.
SETTINGS_LOGINS = [(f"http://{HOST}:{PORT}", "parity@example.com"), (f"http://{HOST}:{PORT}", "second"),
                   ("https://no-icon.invalid", "tester")]
for settings_step_entry in SETTINGS_STEPS:
    if settings_step_entry["settings"] == "Passwords":
        settings_step_entry.update(logins=SETTINGS_LOGINS, settle=3.0)
# MARK: - Text fields and the command bar's answer

# A long title cut at a row's end keeps its cut while the row is held, frame by frame, and the row's speaker (the
# page plays a tone too faint to hear) shrinks with the row. The close button shows only under the pointer in the key
# window, so its press needs the pointer tier. Then the text field's keys as in an `NSTextField`, the Russian
# layout's letters on the keys included, and the command bar's answer reached with the arrows.
INPUT_STEPS: list[dict] = [
    {"name": "long-title-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "long-title-page", "type": "openarc-parity.localhost:47731/long-title.html\n", "settle": 2.5},
    {"name": "long-title-away", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.0},
    {"name": "tab-row-press", "press_hold": "browser.sidebar.tab.", "label": "Shopping Cart", "inside": 120,
     "hold_for": 2.5, "settle": 1.0},
    {"name": "text-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "text-typed", "type": "hello wide world", "settle": 1.0},
    {"name": "text-option-delete", "keys": ["alt+delete"], "settle": 0.8},
    {"name": "text-option-left", "keys": ["alt+left"], "type": "big ", "settle": 0.8},
    {"name": "text-transpose", "keys": ["ctrl+t"], "settle": 0.8},
    # Edit ▸ Undo: the menu item in AppKit, its action in the GPUI copy, whose menus a window in the background
    # leaves disabled.
    {"name": "text-undo", "keys": ["cmd+z"], "gpui_control": "action text_services::Undo", "settle": 0.8},
    {"name": "text-command-delete", "keys": ["cmd+delete"], "settle": 0.8},
    {"name": "text-control-a", "keys": ["ctrl+a"], "type": "Q", "settle": 0.8},
    {"name": "text-select-word", "keys": ["alt+shift+right"], "settle": 0.8},
    {"name": "text-select-to-end", "keys": ["cmd+shift+right"], "settle": 0.8},
    {"name": "text-left", "keys": ["left"], "settle": 0.6},
    {"name": "text-option-forward-delete", "keys": ["alt+forwarddelete"], "settle": 0.8},
    # The Russian layout's letters on the keys: Command-Delete, then Control-A (ф) and Control-K (л).
    {"name": "text-russian-typed", "type": " one two", "settle": 0.8},
    {"name": "text-russian-control-a", "keys": ["ctrl+a@ф"], "type": "Z", "settle": 0.8},
    {"name": "text-russian-control-k", "keys": ["ctrl+k@л"], "settle": 0.8},
    {"name": "text-russian-end", "keys": ["ctrl+e@у"], "settle": 0.6},
    {"name": "text-russian-command-delete", "keys": ["cmd+delete"], "settle": 0.8},
    {"name": "text-closed", "keys": ["escape"], "settle": 0.6},
    # Up from the top row selects the answer above the list, Down comes back, Return opens or copies the answer.
    {"name": "answer-arrow-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answer-arrow-typed", "type": "brad pitt", "settle": 3.0},
    {"name": "answer-arrow-up", "keys": ["up"], "settle": 0.8},
    {"name": "answer-arrow-down", "keys": ["down"], "settle": 0.8},
    {"name": "answer-arrow-up-again", "keys": ["ctrl+p"], "settle": 0.8},
    {"name": "answer-arrow-opened", "keys": ["return"], "settle": 3.0},
    {"name": "answer-arrow-closed", "keys": ["cmd", "w"], "settle": 1.5},
    {"name": "answer-copy-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answer-copy-typed", "type": "12*(3+4)", "settle": 1.2},
    {"name": "answer-copy-up", "keys": ["up"], "settle": 0.8},
    {"name": "answer-copied", "keys": ["return"], "settle": 0.5},
    {"name": "answer-copy-closed", "keys": ["escape"], "settle": 0.6},
    # Settings ▸ Search with Search Engine Suggestions and Instant Answers off: the command bar shows no answer for a
    # sum or a name and lists none of the engine's suggestions; then both on again.
    {"name": "answers-off", "relaunch_defaults": {"browser.settings.instantAnswersEnabled": False,
                                                  "browser.settings.searchEngineSuggestionsEnabled": False},
     "settle": 2.5},
    {"name": "answers-off-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answers-off-sum", "type": "12*(3+4)", "settle": 1.5},
    {"name": "answers-off-sum-closed", "keys": ["escape"], "settle": 0.6},
    {"name": "answers-off-lookup-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answers-off-lookup", "type": "tom hanks", "settle": 3.0},
    {"name": "answers-off-closed", "keys": ["escape"], "settle": 0.6},
    {"name": "answers-off-settings", "settings": "Search", "settle": 1.5},
    {"name": "answers-on", "relaunch_defaults": {"browser.settings.instantAnswersEnabled": True,
                                                 "browser.settings.searchEngineSuggestionsEnabled": True},
     "settle": 2.5},
]
SCENARIO.extend(INPUT_STEPS)

# Quit while a download is under way (the page trickles its file for a minute): the warning names the downloads
# whatever Warn Before Quitting says, and Escape (Cancel) keeps the app and the download. A site with a hover preview
# (Linear's recent pages) lists Hover Preview among its settings in the site control center. A second profile brings
# the Profiles pane's picker of whose search engine, new-documents app and download folder it shows, and the small
# window's profile button beside Open in.
PROFILE_STEPS: list[dict] = [
    {"name": "quit-download-setup", "relaunch_defaults": {"browser.settings.warnBeforeQuitting": False}, "settle": 2.5},
    {"name": "quit-download-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "quit-download-start", "type": "openarc-parity.localhost:47731/download-slow.html\n", "settle": 3.0},
    {"name": "quit-download-warning", "menubar_press": "OpenArc > Quit OpenArc", "gpui_action": "openarc::Quit",
     "popup": True, "popup_inset": 0, "settle": 1.5},
    {"name": "quit-download-kept", "settle": 1.0},
    {"name": "hover-preview-site-open", "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "hover-preview-site", "type": "https://linear.app\n", "settle": 5.0},
    {"name": "hover-preview-site-controls", "menubar_press": "View > Open Extensions",
     "gpui_action": "openarc::OpenExtensions", "settle": 1.5, "popup_arrow": 11},
    {"name": "profile-second", "settings": "Profiles", "settings_action": "browser.settings.new-profile", "settle": 2.5},
    # Both copies start again, the Settings window gone, with both profiles.
    {"name": "profile-relaunch", "relaunch_defaults": {}, "settle": 2.5},
    {"name": "profile-small-window", "windows": "small", "url": "openarc-parity.localhost:47731/green.html",
     "settle": 2.5},
]
# They run only when named: one reaches a site on the network and one makes a profile.
for profile_step_entry in PROFILE_STEPS:
    profile_step_entry["by_name"] = True
SCENARIO.extend(PROFILE_STEPS)

# The real pointer and the front on what other steps press over accessibility or post to the process (`--pointer`,
# OPENARC_PARITY_ALLOW_FRONT=1): a tab row's close button hovered, held (it darkens), dragged off over the row's title
# (it lets go), back (pressed again) and let go off it (nothing closes), then clicked (the tab closes); the answer card
# hovered, held and clicked; What's New from the Help menu and from the command bar; docked Developer Tools opened by
# the page menu's Inspect, their panel tabs clicked and scrolled with a mouse wheel, the first click acting, and closed
# by their own close button.
CLOSE_PRESS = [["move", 0, 0], ["wait", 0.8], ["capture", "hovered"], ["down"], ["wait", 0.4], ["capture", "held"],
               ["move", -60, 0], ["wait", 0.4], ["capture", "off"], ["move", 0, 0], ["wait", 0.4], ["capture", "back"],
               ["move", -60, 0], ["up"], ["wait", 0.6], ["capture", "released"], ["move", 0, 0], ["wait", 0.6],
               ["down"], ["up"], ["wait", 1.2], ["capture", "closed"]]
DEVTOOLS_CLICK = {"composite": "both", "pointer": True,
                  "pointer_sequence": [["move", 0, 0], ["wait", 0.3], ["down"], ["up"], ["wait", 1.5],
                                       ["capture", "after"]]}
POINTER_CHECK_STEPS: list[dict] = [
    {"name": "close-button-press", "element": "browser.sidebar.tab.", "label": "Orange", "offset": [-18, None],
     "pointer_sequence": CLOSE_PRESS, "pointer": True},
    {"name": "answer-mouse-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "answer-mouse-typed", "type": "brad pitt", "settle": 3.0},
    {"name": "answer-mouse-click", "element": "browser.command.instant-answer", "composite": "both",
     "pointer_sequence": [["move", 0, 0], ["wait", 0.6], ["capture", "hovered"], ["down"], ["wait", 0.3],
                          ["capture", "held"], ["up"], ["wait", 3.0], ["capture", "opened"]], "pointer": True},
    {"name": "answer-mouse-closed", "keys": ["cmd", "w"], "settle": 1.5},
    {"name": "whats-new-menu", "whats_new_open": "menu", "pointer": True, "front": True},
    {"name": "whats-new-menu-closed", "keys": ["cmd", "w"], "settle": 1.0},
    {"name": "whats-new-command", "whats_new_open": "command", "pointer": True, "front": True},
    {"name": "whats-new-command-closed", "keys": ["cmd", "w"], "settle": 1.0},
    {"name": "devtools-inspect", "menu": "browser.page", "at": [700, 400, 40, 40], "right_click": True,
     "choose": "Inspect", "composite": "both", "settle": 3.0, "pointer": True},
    {"name": "devtools-probe", "at": [1023, 500], "composite": "both", "pointer": True,
     "pointer_sequence": [["move", 0, 0], ["wait", 0.3], ["down"], ["up"], ["wait", 1.5], ["capture", "first"],
                          ["down"], ["up"], ["wait", 1.5], ["capture", "second"], ["move", 66, 0], ["wait", 0.3],
                          ["down"], ["wait", 0.2], ["up"], ["wait", 1.5], ["capture", "third"]]},
    # Docked at the right (points in the window): the Styles pane's tabs, the Console tab and Elements again, a node
    # of the page's tree, the wheel over the Styles pane, and the close button at the toolbar's end.
    {"name": "devtools-click-computed", "at": [1023, 500], **DEVTOOLS_CLICK},
    {"name": "devtools-click-layout", "at": [1089, 500], **DEVTOOLS_CLICK},
    {"name": "devtools-click-styles", "at": [958, 500], **DEVTOOLS_CLICK},
    {"name": "devtools-click-console", "at": [1071, 24], **DEVTOOLS_CLICK},
    {"name": "devtools-click-elements", "at": [1004, 24], **DEVTOOLS_CLICK},
    {"name": "devtools-click-node", "at": [980, 95], **DEVTOOLS_CLICK},
    {"name": "devtools-wheel", "at": [1100, 650], "composite": "both", "pointer": True,
     "pointer_sequence": [["move", 0, 0], ["wait", 0.3], ["scroll", -6], ["wait", 1.2], ["capture", "down"],
                          ["scroll", 6], ["wait", 1.2], ["capture", "up"]]},
    {"name": "devtools-close-click", "at": [1250, 24], **DEVTOOLS_CLICK},
    {"name": "devtools-real-bottom-ready", "relaunch_defaults": {"browser.devtools.dockSide": 1}, "settle": 2.5},
    {"name": "devtools-real-bottom", "menu": "browser.page", "at": [700, 200, 40, 40], "right_click": True,
     "choose": "Inspect", "composite": "both", "settle": 3.0, "pointer": True},
    {"name": "devtools-bottom-console", "at": [366, 565], **DEVTOOLS_CLICK},
    {"name": "devtools-bottom-network", "at": [494, 565], **DEVTOOLS_CLICK},
    {"name": "devtools-bottom-elements", "at": [300, 565], **DEVTOOLS_CLICK},
    {"name": "devtools-bottom-computed", "at": [1036, 592], **DEVTOOLS_CLICK},
    {"name": "devtools-bottom-wheel", "at": [1100, 720], "composite": "both", "pointer": True,
     "pointer_sequence": [["move", 0, 0], ["wait", 0.3], ["scroll", -6], ["wait", 1.2], ["capture", "down"],
                          ["scroll", 6], ["wait", 1.2], ["capture", "up"]]},
    {"name": "devtools-bottom-close", "at": [1249, 565], **DEVTOOLS_CLICK},
    {"name": "devtools-real-docked-again", "relaunch_defaults": {"browser.devtools.dockSide": 0}, "settle": 2.5},
]
SCENARIO.extend(POINTER_CHECK_STEPS)
# Edit on the first sign-in's row (no-icon.invalid's, first by host) opens its editor as a sheet over Settings, the
# copies taking Touch ID as given (`OPENARC_PARITY_AUTHENTICATION`); Cancel closes it.
SETTINGS_STEPS.insert(
    SETTINGS_PANES.index("Passwords") + 1,
    {"name": "settings-password-edit", "settings": "Passwords", "logins": SETTINGS_LOGINS, "settle": 1.5,
     "settings_press": "browser.settings.password.edit", "answer": "Cancel"})
SCENARIO.extend(SETTINGS_STEPS)
# About OpenArc: a window of its own, centered on the screen. The copies' names differ ("OpenArc Parity AppKit",
# "… GPUI"), which the name line shows.
SCENARIO.append({"name": "about", "about": True, "settle": 1.5})
# The task manager: its rows are each copy's own processes, so only the window, header and button compare.
SCENARIO.append({"name": "task-manager", "about": True, "window_width": 620, "menu_path":
                 "Help > Troubleshooting > Open Task Manager", "gpui_action": "openarc::OpenTaskManager",
                 "settle": 3.0})
# The first-run welcome: both copies start again with --show-onboarding (their defaults mark it done), and each step
# after the first presses the step's first button (Skip, Continue, Not Now), as AppKit's all carry one identifier.
# After the imports the history's top sites come (`top-sites`, Skip), then the blocker and the Space's color.
ONBOARDING_STEPS: list[dict] = [
    {"name": f"onboarding-{step}", "onboarding": step, "settle": 1.5}
    for step in ("welcome", "import", "top-sites", "blocker", "theme", "look", "default", "done")
]
# The import runs from the fixture home's browser (`import_home`), passwords and sign-ins unticked: the copies'
# keychain stays out of it. Its result line shows on the step, and its Spaces in the sidebar after the welcome.
ONBOARDING_STEPS.insert(2, {"name": "onboarding-import-run", "onboarding": "import-run", "settle": 4.0,
                            "untick": ["passwords", "signIns"], "press_label": "Import from Cra"})
# Then each newer source of the fixture home (`other_browsers`), picked by its tile and imported with what it offers
# (the unticked items stay so): its result line, and Zen's Space after the welcome.
ONBOARDING_STEPS[3:3] = [
    {"name": f"onboarding-import-{source}", "onboarding": "import-run", "settle": 4.0, "pick": name,
     "press_label": f"Import from {name}"}
    for source, name in (("opera-gx", "Opera GX"), ("yandex", "Yandex Browser"), ("zen", "Zen"), ("orion", "Orion"))
]
SCENARIO.extend(ONBOARDING_STEPS)
SCENARIO.append({"name": "import-sidebar", "agent": "run", "args": ["space", "select", "Reading"], "settle": 2.0,
                 "press_first": "browser.onboarding.button"})
# Resting on the imported closed folder lists its tabs beside the sidebar after 0.5 s, the search field taking the keys:
# before the account steps, which start the copies again without the import and leave Settings in front.
SCENARIO.append({"name": "folder-preview", "hover": "browser.sidebar.folder.", "label": "Papers", "wait": 1.2,
                 "capture_beside": (420, 160), "own_frame": True, "pointer": True})
# Accounts against the loopback account server (`AccountServer`): both copies start again with it, sign in with an
# emailed code, pause sync, and show the signed-in account with its shared links; then they sign out.
SCENARIO.append({"name": "accounts-signed-in", "account": True, "settle": 1.5})
# Sync against OpenArc's own server (`SyncServer`): both copies sign in to one account with an emailed code, the AppKit
# copy makes a Space with a pinned page, and once the GPUI copy pulled it both show Accounts with the last-sync line
# (`sync-account`), then the Space after starting again (`sync`). They sign out and start from the fixture after, so a
# lane can begin here.
SCENARIO.append({"name": "sync", "sync": True, "seeded_profile": True, "settle": 2.0})
# Sharing against OpenArc's own server (`SyncServer`): both copies sign in to one throwaway account and pause sync;
# each shares the first Space (`share-space-confirm`, `share-space-copied`), puts Blue into a folder of its own and
# shares that (`share-folder-confirm`, `share-folder-copied`) from the row menus, Accounts lists both links
# (`share-links`), and each adds the folder back from its `openarc://share/<id>` link (`share-add`, then the window
# with it, `share`). The copied links go to each copy's own pasteboard, never the person's clipboard.
SCENARIO.append({"name": "share", "share": True, "settle": 1.5, "pointer": True})
SCENARIO.append({"name": "share-frames", "share_frames": True, "by_name": True})


def share_frames_step(copies: tuple[Copy, ...], pages: Pages, out: Path) -> dict:
    """Each child must receive its click. None may read a share, even when it targets the main frame."""
    result = {"name": "share-frames", "differs": 0.0}
    url = pages.url("share-frames.html")
    events = pages.server.frame_events
    for copy in copies:
        opened = agent_command(copy, "open", url)
        try:
            opened.communicate(timeout=15)
        except subprocess.TimeoutExpired:
            opened.kill()
            opened.communicate()
            raise
        if opened.returncode or not wait_until(lambda: page_origin(copy, url), 10):
            raise RuntimeError(f"{copy.kind} did not open the frame fixture")
        pause(0.6)
        origin = page_origin(copy, url)
        copy.capture(out / f"share-frames.{copy.kind}.png")
        start = len(events)
        for row in range(3):
            run(["node", str(HERE / "cdp.mjs"), str(copy.debugging_port()), url, "click", "180", str(50 + 100 * row)])
            if not wait_until(lambda: f"/frame-click/{row}" in events[start:], 3):
                break
        pause(1)
        seen = events[start:]
        result[copy.kind + "_events"] = seen
        if seen != [f"/frame-click/{i}" for i in range(3)] or not origin or page_origin(copy, url) != origin:
            result[copy.kind + "_problem"] = f"expected three trusted clicks, no share reads and the original document, got {seen}"
            result["differs"] = 1.0
    return result


def settings_window(copy: Copy) -> dict | None:
    """The copy's Settings window: on screen, beside its browser window, 900 pt wide."""
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    return next((w for w in found if w["window_id"] != copy.window and w.get("is_on_screen")
                 and round(w["bounds"]["width"]) == 900 and w.get("title") != "OpenArc Engine Host"), None)


def press_toolbar_item(copy: Copy, window: dict, title: str) -> bool:
    """Shows a pane: GPUI's sidebar rows carry identifiers; AppKit's are buttons titled with the pane, pressed by
    their row in a fresh accessibility read (its tree lists the toolbar after the pane's content)."""
    if copy.gpui:
        return bool(wait_until(lambda: copy.press(f"browser.settings.pane.{title.lower()}"), 5, 0.5))
    # Pressed over accessibility, as cua-driver's press made the copy active for a moment.
    bounds = window["bounds"]
    if run([str(BIN / "ax"), "presstoolbar", str(copy.pid), str(bounds["x"]), str(bounds["y"]), title],
           check=False).returncode == 0:
        note_own_input()
        return True
    import re
    state = cua("get_window_state", {"pid": copy.pid, "window_id": window["window_id"],
                                      "include_accessibility_tree": True, "query": title})
    found = re.search(r'\[(\d+)\] AXButton "' + re.escape(title) + '"', state.get("tree_markdown", ""))
    if not found:
        return False
    try:
        cua("click", {"element_token": f"{state['snapshot_id']}:{found.group(1)}"})
    except RuntimeError:
        # The pane switch can outlast the press's reply, which then reads as not completed.
        pass
    note_own_input()
    return True


def capture_settings(copy: Copy, window: dict, path: Path) -> None:
    """The Settings window alone. A capture of a child window holds its parent's frame too; the window's own rect
    is cut out of it."""
    whole = path.with_suffix(".whole.png")
    run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(whole)])
    image = Image.open(whole)
    bounds = window["bounds"]
    main = next((w["bounds"] for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])
                 if w["window_id"] == copy.window), bounds)
    scale = image.size[0] / main["width"]
    if abs(image.size[0] - bounds["width"] * scale) < 2:
        image.save(path)
    else:
        x, y = (bounds["x"] - main["x"]) * scale, (bounds["y"] - main["y"]) * scale
        image.crop((round(x), round(y), round(x + bounds["width"] * scale),
                    round(y + bounds["height"] * scale))).save(path)
    whole.unlink(missing_ok=True)


def onboarding_window(copy: Copy) -> dict | None:
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    return next((w for w in found if w.get("is_on_screen") and round(w["bounds"]["width"]) == 820), None)


def onboarding_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    for copy in copies:
        if step["onboarding"] == "welcome":
            copy.stop()
            copy.launch(extra=["--show-onboarding"])
        elif step["onboarding"] == "import-run":
            if "pick" in step and not wait_until(
                    lambda: run([str(BIN / "ax"), "pressradio", str(copy.pid), step["pick"]],
                                check=False).returncode == 0, 6, 0.5):
                result[f"{copy.kind}_problem"] = f"no {step['pick']} tile"
            note_own_input()
            pause(0.5)
            for item in step.get("untick", []):
                copy.press(f"browser.onboarding.item.{item}")
            pressed = wait_until(lambda: run([str(BIN / "ax"), "presslabel", str(copy.pid), step["press_label"]],
                                             check=False).returncode == 0, 6, 0.5)
            note_own_input()
            if not pressed:
                result[f"{copy.kind}_problem"] = f"no {step['press_label']} button"
        elif not wait_until(lambda: copy.press("browser.onboarding.button"), 6, 0.5):
            result[f"{copy.kind}_problem"] = "no onboarding button"
    pause(step.get("settle", 1.0))
    shots = {}
    for copy in copies:
        window = wait_until(lambda: onboarding_window(copy), 30, 0.5)
        if window is None:
            result[f"{copy.kind}_problem"] = "no welcome window"
            continue
        if step["onboarding"] == "top-sites":
            favorites = copy.elements("browser.onboarding.favorite.")
            pins = copy.elements("browser.onboarding.pinned.")
            if not favorites or not pins or len(favorites) + len(pins) != 9:
                result[f"{copy.kind}_problem"] = f"expected 9 suggested sites, got {len(favorites)} + {len(pins)}"
        # A step that grows the window animates to its height.
        pause(0.5)
        window = onboarding_window(copy) or window
        path = out / f"{name}.{copy.kind}.png"
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(path)])
        shots[copy.kind] = path
        result[f"{copy.kind}_frame"] = [round(window["bounds"][key]) for key in ("x", "y", "width", "height")]
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


def about_window(copy: Copy, width: int = 440) -> dict | None:
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    return next((w for w in found if w.get("is_on_screen") and round(w["bounds"]["width"]) == width), None)


def about_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    shots = {}
    width = step.get("window_width", 440)
    menu_path = step.get("menu_path", "OpenArc > About OpenArc")
    for copy in copies:
        if about_window(copy, width) is None:
            if copy.gpui:
                answer = copy.control(f"action {step.get('gpui_action', 'openarc::OpenAbout')}")
                if answer != "ok":
                    result[f"{copy.kind}_problem"] = answer
            elif run([str(BIN / "ax"), "menubarpress", str(copy.pid), menu_path], check=False).returncode:
                result[f"{copy.kind}_problem"] = f"no menu item {menu_path}"
            note_own_input()
    pause(step.get("settle", 1.0))
    # AppKit's About and Task Manager activate their app as they open; both are captured inactive, as the
    # background run captures them.
    if FRONT_ALLOWED and copy_in_front():
        send_to_back()
    for copy in copies:
        window = wait_until(lambda: about_window(copy, width), 10, 0.3)
        if window is None:
            result[f"{copy.kind}_problem"] = "no About window"
            continue
        path = out / f"{name}.{copy.kind}.png"
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(path)])
        shots[copy.kind] = path
        result[f"{copy.kind}_frame"] = [round(window["bounds"][key]) for key in ("x", "y", "width", "height")]
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


def password_service(copy: Copy) -> str:
    """The keychain service of the copy's window profile's sign-ins (`BrowserKeychainPasswordStore`)."""
    return f"com.levochkaa.OpenArc.passwords.Default.runtime-{copy.suffix}"


def set_logins(copies: tuple[Copy, ...], logins: list[tuple[str, str]], keep: bool) -> None:
    """Writes the made-up sign-ins into each copy's own keychain service, or takes them out again. Only the copies'
    services are touched; the item's account is the origin and username as the stores keep them. `parity/keychain`
    writes them, signed as the copies are, so a copy reads a password (Copy, Edit) without a keychain prompt."""
    for copy in copies:
        for origin, username in logins:
            account = f"{origin}\n{username}"
            if keep:
                run([str(BIN / "keychain"), "add", password_service(copy), account,
                     f"OpenArc: {origin.split('://')[-1].split(':')[0]}", "parity"], check=False)
            else:
                run([str(BIN / "keychain"), "delete", password_service(copy), account], check=False)


def settings_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    if step.get("logins"):
        set_logins(copies, step["logins"], True)
        try:
            return settings_pane_step(step, copies, out)
        finally:
            set_logins(copies, step["logins"], False)
    return settings_pane_step(step, copies, out)


def settings_pane_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    shots = {}
    for copy in copies:
        window = settings_window(copy)
        if window is None:
            if copy.gpui:
                answer = copy.control("action openarc::OpenSettings")
                if answer != "ok":
                    result[f"{copy.kind}_problem"] = answer
            elif run([str(BIN / "ax"), "menubarpress", str(copy.pid), "OpenArc > Settings…"], check=False).returncode:
                result[f"{copy.kind}_problem"] = "no menu item OpenArc > Settings…"
            note_own_input()
            window = wait_until(lambda: settings_window(copy), 10, 0.3)
        if window is None:
            result[f"{copy.kind}_problem"] = "no Settings window"
            continue
        if not press_toolbar_item(copy, window, step["settings"]):
            result[f"{copy.kind}_problem"] = f"no toolbar item {step['settings']}"
    pause(step.get("settle", 1.0))
    if "settings_action" in step:
        # New Profile updates the pane in place. It does not open a sheet.
        for copy in copies:
            if not copy.press(step["settings_action"]):
                result[f"{copy.kind}_problem"] = f"no control {step['settings_action']}"
            elif not wait_until(lambda: copy.elements("browser.settings.profile-settings.profile"), 5, 0.3):
                result[f"{copy.kind}_problem"] = "no profile settings picker"
        pause(step.get("settle", 1.0))
    if "settings_press" in step:
        return settings_sheet_step(step, copies, out, result)
    # Settings activates the AppKit copy as it opens; both are captured inactive.
    if FRONT_ALLOWED and copy_in_front():
        send_to_back()
    for copy in copies:
        window = settings_window(copy)
        if window:
            path = out / f"{name}.{copy.kind}.png"
            capture_settings(copy, window, path)
            shots[copy.kind] = path
            result[f"{copy.kind}_frame"] = [round(window["bounds"][key]) for key in ("x", "y", "width", "height")]
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


def settings_sheet_step(step: dict, copies: tuple[Copy, ...], out: Path, result: dict) -> dict:
    """Presses a control of the shown pane (`presses` times) and captures the alert sheet it opens over Settings (a
    window of its own), then answers it with `answer`. For a pop-up, `settings_choices` names the items chosen in turn
    (one press each), the last one opening the sheet. With `settings_pointer` the real pointer clicks the control,
    its copy brought to the front; `settings_scroll` scrolls the pane to the control first (the pointer's wheel, or
    in the background cua-driver's scroll at the window); `sheet_width` is the widest window taken for the sheet (a save panel's is wider);
    `save_to` names a folder the save panel goes to (⇧⌘G, each copy a folder of its own there) before Save, the
    result saying whether `saved` came to be in it."""
    name = step["name"]
    shots = {}
    choices = step.get("settings_choices", [])

    def press(copy: Copy, choice: str | None) -> bool:
        if step.get("settings_pointer"):
            run(["/usr/bin/swift", "-e", "import AppKit; _ = NSRunningApplication(processIdentifier: "
                 f"{copy.pid})?.activate(options: [])"], check=False)
            pause(0.8)
            window = settings_window(copy)
            if window and step.get("settings_scroll"):
                # The pointer's wheel scrolls the pane down to the control, as a person's does, again while the
                # control is still below the window (AppKit's pane takes fewer lines per wheel step).
                bounds = window["bounds"]
                move_pointer(bounds["x"] + bounds["width"] / 2, bounds["y"] + bounds["height"] * 0.6)
                for _ in range(6):
                    run(["/usr/bin/swift", "-e", "import CoreGraphics; import Foundation\n"
                         f"for _ in 0..<{step['settings_scroll']} {{ CGEvent(scrollWheelEvent2Source: nil, "
                         "units: .line, wheelCount: 1, wheel1: -5, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap); "
                         "usleep(30000) }"], check=False)
                    note_own_input()
                    pause(1.0)
                    shown = copy.elements(step["settings_press"])
                    if shown and shown[0]["frame"][1] + shown[0]["frame"][3] <= bounds["y"] + bounds["height"]:
                        break
            elements = copy.elements(step["settings_press"])
            if not elements:
                return False
            x, y, width, height = elements[0]["frame"]
            move_pointer(x + width / 2, y + height / 2)
            pause(0.2)
            click_at(x + width / 2, y + height / 2)
            return True
        window = settings_window(copy) if step.get("settings_scroll") else None
        if window:
            # In the background a scroll at the window brings the control into it: GPUI's press is
            # a click at the control's middle, which lands nowhere while the control is scrolled out of the pane.
            bounds = window["bounds"]
            target = {"pid": copy.pid, "window_id": window["window_id"]}
            for _ in range(6):
                shown = copy.elements(step["settings_press"])
                if not shown or shown[0]["frame"][1] + shown[0]["frame"][3] <= bounds["y"] + bounds["height"]:
                    break
                # cua-driver scrolls at a point of the window's own capture, which it takes first.
                state = cua("get_window_state", dict(target, include_accessibility_tree=False, max_dimension=400))
                cua("scroll", dict(target, direction="down", amount=step["settings_scroll"],
                                   x=state.get("screenshot_width", 400) / 2, y=state.get("screenshot_height", 400) * 0.6))
                pause(0.8)
        if not copy.press(step["settings_press"]):
            return False
        if choice is None:
            return True
        # The pop-up's menu runs its loop as it opens; its item is pressed over accessibility.
        pause(0.8)
        return bool(wait_until(lambda: run([str(BIN / "ax"), "menupress", str(copy.pid), choice],
                                           check=False).returncode == 0, 5, 0.5))

    for copy in copies:
        if choices:
            for choice in choices[:-1]:
                press(copy, choice)
                pause(0.8)
        else:
            for _ in range(step.get("presses", 1) - 1):
                copy.press(step["settings_press"])
                pause(0.8)
        # A save panel may be the system's panel service's window, not the copy's.
        service = step.get("sheet_width", 600) > 600
        listed = {} if service else {"pid": copy.pid}
        known = {w["window_id"] for w in cua("list_windows", listed).get("windows", [])}
        if not press(copy, choices[-1] if choices else None):
            result[f"{copy.kind}_problem"] = f"no control {step['settings_press']}"
            continue

        def sheet() -> dict | None:
            found = cua("list_windows", listed).get("windows", [])
            # A pop-up's menu, still fading out after its item was picked, lies above the windows' level.
            return next((w for w in found if w["window_id"] not in known and w.get("is_on_screen")
                         and w.get("layer", 0) == 0
                         and w["bounds"]["width"] < step.get("sheet_width", 600)
                         and (w.get("pid") == copy.pid or "Save" in (w.get("app_name") or ""))), None)
        window = wait_until(sheet, 5, 0.3)
        if window is None:
            result[f"{copy.kind}_problem"] = "no sheet"
            continue
        pause(step.get("settle", 1.0))
        path = out / f"{name}.{copy.kind}.png"
        # A sheet's capture holds its parents too: its own rect is cut out of it.
        capture_settings(copy, window, path)
        shots[copy.kind] = path
        panel = window.get("pid") or copy.pid
        result[f"{copy.kind}_panel"] = window.get("app_name")
        if "save_to" in step:
            folder = Path(step["save_to"]) / copy.kind
            folder.mkdir(parents=True, exist_ok=True)
            # Go to Folder, the folder's path, then back in the panel.
            run([str(BIN / "ax"), "post", str(panel), "cmd+shift+g"], check=False)
            pause(1.0)
            run([str(BIN / "ax"), "type", str(panel), str(folder)], check=False)
            pause(0.5)
            run([str(BIN / "ax"), "post", str(panel), "return"], check=False)
            note_own_input()
            pause(1.0)
        if step.get("answer") and run([str(BIN / "ax"), "presslabel", str(panel), step["answer"]],
                                      check=False).returncode:
            result[f"{copy.kind}_problem"] = f"no button {step['answer']!r}"
        note_own_input()
        if "save_to" in step:
            saved = Path(step["save_to"]) / copy.kind / step.get("saved", "")
            result[f"{copy.kind}_saved"] = bool(wait_until(saved.exists, 5, 0.3))
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


# MARK: - Comparing


def load(path: Path, size: tuple[int, int] | None = None) -> Image.Image:
    image = Image.open(path).convert("RGB")
    if size and image.size != size:
        canvas = Image.new("RGB", size, (255, 0, 255))
        canvas.paste(image, (0, 0))
        image = canvas
    return image


# What a run compares its steps with: the pictures and facts of the run last accepted as the reference
# (`run --accept`), kept beside the copies, outside the repository. A step without a stored reference only plays and
# keeps its picture.
REFERENCE = WORK / "reference"
ACCEPT = [False]


def plain(value):
    """A value as JSON gives it back (tuples as lists), so it compares with a stored one."""
    return json.loads(json.dumps(value))


def reference(name: str, key: str, value):
    """A step's fact (a menu's items, a window's frame) as the accepted run had it; this run's own where none is
    stored, so the step compares it with nothing. `--accept` stores this run's."""
    path = REFERENCE / f"{name}.{key}.json"
    if ACCEPT[0]:
        REFERENCE.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(value))
    return json.loads(path.read_text()) if path.exists() else plain(value)


@timed("comparing")
def compare(name: str, path: Path, out: Path) -> dict:
    """The step's picture beside the accepted run's and where they differ; the score is the share of pixels that
    differ visibly. Without a stored picture the step's own is all there is."""
    stored = REFERENCE / f"{name}.png"
    if ACCEPT[0]:
        REFERENCE.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, stored)
    if not stored.exists():
        # Nothing to compare with: the step played and its picture is kept.
        return {"differs": 0.0, "unreferenced": True, "captured": Path(path).name}
    before, now = Image.open(stored), Image.open(path)
    size = (max(before.width, now.width), max(before.height, now.height))
    before, now = load(stored, size), load(path, size)
    difference = ImageChops.difference(before, now).convert("L")
    changed = difference.point(lambda value: 255 if value > 24 else 0)
    share = ImageStat.Stat(changed).mean[0] / 255
    heat = Image.blend(ImageOps.grayscale(before).convert("RGB"), Image.new("RGB", size, (0, 0, 0)), 0.55)
    heat.paste(Image.new("RGB", size, (255, 40, 40)), (0, 0), changed)
    scale = 0.5
    panes = [image.resize((int(size[0] * scale), int(size[1] * scale)), Image.LANCZOS) for image in (before, now, heat)]
    label = 36
    sheet = Image.new("RGB", (sum(p.width for p in panes) + 2 * 12, panes[0].height + label), (24, 24, 24))
    draw = ImageDraw.Draw(sheet)
    x = 0
    for title, pane in zip(("Reference", "This run", f"differs: {share:.1%}"), panes):
        sheet.paste(pane, (x, label))
        draw.text((x + 10, 10), title, fill=(235, 235, 235))
        x += pane.width + 12
    sheet_path = out / f"{name}.compare.png"
    sheet.save(sheet_path)
    return {"differs": round(share, 4), "compare": sheet_path.name}


def leading_edge(image: Image.Image, y: int) -> float | None:
    """Where the page starts on line `y`: the first column of the page's color, as the window's right half shows it
    (a page of any color, the fixture's gray one too)."""
    row = list(image.crop((0, y, image.width, y + 1)).convert("L").tobytes())
    page = row[image.width * 3 // 4]
    return next((float(x) for x, value in enumerate(row) if abs(value - page) <= 12 and value > 60), None)


@timed("comparing")
def analyse_motion(name: str, frames_dir: Path, copies: tuple[Copy, ...], sent: dict, out: Path,
                   edge_y: float | None = None, crop: list[float] | None = None, *, peek: dict | None = None) -> dict:
    """Progress of each window from its state before the input to its final one, per frame, aligned on the input.

    Progress is 1 − |frame − last| / |first − last| over the whole window, so a fade, a slide and a resize all read as
    0 → 1, and the two curves compare timing and easing without knowing what moved. `crop` (fractions of the window:
    left, top, right, bottom) measures only that part, as a live page beside the sidebar moves on its own."""
    curves: dict[str, list[tuple[float, float]]] = {}
    strips: dict[str, list[Image.Image]] = {}
    summary: dict = {}
    for copy in copies:
        # Preview sidecars next to saved frames have no timestamp of their own.
        files = sorted((frames_dir / str(copy.window)).glob("*[0-9].png" if peek else "*.png"),
                       key=lambda f: float(f.stem))
        if len(files) < 2 or (peek and copy.kind not in sent):
            summary[copy.kind] = {"frames": len(files)}
            if peek:
                summary[copy.kind]["problem"] = "missing input or frames"
            continue
        times = [float(f.stem) - sent[copy.kind] for f in files]
        if peek and not times[0] < 0 < times[-1]:
            summary[copy.kind] = {"frames": len(files), "problem": "no frames bracketing the input",
                                  "range_ms": [round(times[0], 1), round(times[-1], 1)]}
            continue
        before = max((i for i, t in enumerate(times) if t <= 0), default=0)
        curve = []
        if edge_y is not None:
            # Frames are half the window's size in points.
            edges = [leading_edge(Image.open(f), int(edge_y / 2)) for f in files]
            start, end = edges[before], edges[-1]
            span = (end - start) if start is not None and end is not None and end != start else None
            for t, edge in zip(times, edges):
                if span is not None and edge is not None:
                    curve.append((t, max(-0.2, min(1.2, (edge - start) / span))))
            span = abs(span or 0) * 2 / 255
        else:
            def measured(image: Image.Image) -> Image.Image:
                if crop:
                    width, height = image.size
                    image = image.crop((round(crop[0] * width), round(crop[1] * height), round(crop[2] * width),
                                        round(crop[3] * height)))
                return image.convert("L").resize((320, 205))

            heights, widths, small = [], [], []
            for path in files:
                with Image.open(path) as image:
                    small.append(measured(image))
                    if peek and "card_color" in peek:
                        heights.append(peek_page_height(image, peek["card_color"]))
                    if peek and ("zoom" in peek or (name in ("peek-open", "peek-origin-open") and path == files[-1])):
                        widths.append(peek_label_width(image))
            first, last = small[before], small[-1]
            span = ImageStat.Stat(ImageChops.difference(first, last)).mean[0]
            if span or not peek:
                for t, image in zip(times, small):
                    remaining = ImageStat.Stat(ImageChops.difference(image, last)).mean[0]
                    curve.append((t, max(0.0, min(1.2, 1 - remaining / (span or 1e-6)))))
        curves[copy.kind] = curve
        started = next((t for t, p in curve if t >= 0 and p > 0.05), None)
        finished = next((t for t, p in curve if t >= 0 and p > 0.95), None)
        summary[copy.kind] = {"frames": len(files), "starts_ms": round(started, 1) if started is not None else None,
                              "ends_ms": round(finished, 1) if finished is not None else None,
                              "changed": round(span / 255, 4)}
        if peek:
            facts = summary[copy.kind]
            facts["range_ms"] = [round(times[0], 1), round(times[-1], 1)]
            if name in ("peek-open", "peek-origin-open"):
                copy.peek_label_width = widths[-1]
            if "zoom" in peek:
                check_peek_zoom(facts, peek["zoom"], copy.peek_label_width, times, widths)
            # In background GPUI the first Escape dismisses Find and can leave the card open.
            if name in ("peek-closed", "peek-origin-close", "peek-from-page-closed",
                        "peek-second-closed", "peek-restored-closed") or (
                    name == "peek-find-closed" and (FRONT_ALLOWED or not copy.gpui)):
                check_peek_closing(facts, files, before, name in ("peek-second-closed", "peek-restored-closed"))
            if color := peek.get("card_color"):
                opening = peek["peek"] == "shift_click" or peek.get("reopen", False)
                check_peek_transition(facts, opening, times, heights, copy.peek_page_heights.get(color))
                if opening:
                    facts["document"] = peek_document(files, times, color)
                if opening and "problem" not in facts:
                    copy.peek_page_heights.setdefault(color, heights[-1])
        # Frames every ~33 ms from the input on, for the strip.
        picks, next_time = [], 0.0
        for t, f in zip(times, files):
            if t >= next_time and len(picks) < 12:
                picks.append(Image.open(f).convert("RGB").resize((256, 164), Image.LANCZOS))
                next_time = t + 33
        strips[copy.kind] = picks
    curves = {kind: curve for kind, curve in curves.items() if curve}
    if curves:
        plot_curves(curves, out / f"{name}.curve.png", name)
        summary["curve"] = f"{name}.curve.png"
    if strips:
        rows = [strips.get(copy.kind, []) for copy in copies]
        width = max(len(row) for row in rows) * 260
        sheet = Image.new("RGB", (max(width, 260), 2 * 168), (24, 24, 24))
        for y, row in enumerate(rows):
            for x, image in enumerate(row):
                sheet.paste(image, (x * 260, y * 168))
        sheet.save(out / f"{name}.strip.png")
        summary["strip"] = f"{name}.strip.png"
    return summary


def plot_curves(curves: dict, path: Path, title: str) -> None:
    width, height, margin = 760, 320, 40
    image = Image.new("RGB", (width, height), (255, 255, 255))
    draw = ImageDraw.Draw(image)
    # Each curve from its own last still frame: how long the input took to arrive is reported apart from the motion.
    aligned = {}
    for kind, curve in curves.items():
        begin = next((t for t, p in curve if t >= 0 and p > 0.05), None)
        before = max((t for t, p in curve if begin is not None and t < begin), default=begin or 0.)
        aligned[kind] = [(t - before, p) for t, p in curve]
    curves = aligned
    end = min(max(max(t for t, _ in curve) for curve in curves.values()), 400.)
    start = -50.0

    def point(t, p):
        return (margin + (t - start) / (end - start) * (width - 2 * margin),
                height - margin - p * (height - 2 * margin))

    draw.line([point(start, 0), point(end, 0)], fill=(200, 200, 200))
    draw.line([point(start, 1), point(end, 1)], fill=(200, 200, 200))
    draw.line([point(0, 0), point(0, 1.1)], fill=(160, 160, 160))
    for ms in range(0, int(end) + 1, 50):
        x, _ = point(ms, 0)
        draw.text((x - 8, height - margin + 6), f"{ms}", fill=(110, 110, 110))
    colors = {"peer": (30, 110, 230), "gpui": (225, 80, 40)}
    for kind, curve in curves.items():
        draw.line([point(t, p) for t, p in curve if t >= start], fill=colors[kind], width=2)
        for t, p in curve:
            if t >= start:
                x, y = point(t, p)
                draw.ellipse([x - 2, y - 2, x + 2, y + 2], fill=colors[kind])
    draw.text((margin, 10), f"{title}: progress per frame, ms from the last still frame",
              fill=(40, 40, 40))
    image.save(path)


def outcome(result: dict) -> str:
    """A step's line: how much its pictures differ, or for a step judged by something else (where a window landed,
    whether a switch is on) whether that matched, as its 0 or 1 says."""
    if "skipped" in result:
        return "skipped"
    problems = sorted(key for key in result if key.endswith("_problem"))
    flagged = (f"; problems: {', '.join(problems)}" if problems else "") + (
        "; played again" if "played_again" in result else "")
    if any(key.endswith("_pane_titles") for key in result):
        missed = sorted(key[:-len("_page_key_problem")] for key in result if key.endswith("_page_key_problem"))
        return f"wrong keyboard focus in {', '.join(missed)}" if missed else "page focus restored"
    if "gpui_pip" in result and "compare" not in result:
        # The main window's pixel difference is independent of whether the video closed.
        return ("video window not as expected" if any(k != "screen_problem" for k in problems)
                else "video window as expected") + flagged
    if "compare" not in result:
        criterion = next((label for key, label in (("moved", "window frames"), ("frames", "window frames"),
                                                   ("gpui_enabled", "switch states"))
                          if key in result), None)
        if criterion:
            return f"{criterion} {'as expected' if result.get('differs', 1.0) == 0 else 'not as expected'}{flagged}"
    if result.get("unreferenced"):
        return "played, no reference to compare with" + flagged
    return f"differs {result.get('differs', 1.0):.1%}" + flagged


def report(results: list[dict], out: Path) -> Path:
    rows = []
    for result in results:
        name = html.escape(result["name"])
        if "skipped" in result:
            rows.append(f"<h2>{name}</h2><p>skipped: {html.escape(result['skipped'])}</p>")
            continue
        problems = " ".join(html.escape(f"{k}: {v}") for k, v in result.items() if k.endswith("_problem"))
        block = [f"<h2>{name} — {html.escape(outcome(result))}</h2>"]
        if problems:
            block.append(f"<p class=problem>{problems}</p>")
        if requests := result.get("blocked_sheet_requests"):
            block.append("<pre>" + html.escape("\n".join(requests)) + "</pre>")
        motion = result.get("motion")
        if motion:
            facts = {k: v for k, v in motion.items() if k in ("peer", "gpui")}
            block.append(f"<pre>{html.escape(json.dumps(facts, indent=1))}</pre>")
            if "curve" in motion:
                block.append(f"<img src='{motion['curve']}'>")
            if "strip" in motion:
                block.append(f"<p>Every ~33 ms from the input</p><img src='{motion['strip']}'>")
        menu = result.get("menu")
        if menu:
            columns = "".join(
                f"<td><b>{kind}</b><pre>{html.escape(chr(10).join(items) if isinstance(items, list) else items)}</pre></td>"
                for kind, items in menu.items())
            block.append(f"<table><tr>{columns}</tr></table>")
            for key in ("menu_missing", "menu_extra"):
                if result.get(key):
                    block.append(f"<p class=problem>{key}: {html.escape(', '.join(result[key]))}</p>")
        if "compare" in result:
            block.append(f"<img src='{result['compare']}'>")
        elif result.get("captured"):
            block.append(f"<img src='{html.escape(result['captured'], quote=True)}'>")
        captures = {tag: value for tag, value in result.items()
                    if isinstance(value, dict) and ("compare" in value or "captured" in value)}
        captures.update(result.get("captures", {}))
        for tag, capture in captures.items():
            if image := capture.get("compare") or capture.get("captured"):
                block.append(f"<p>{html.escape(tag)}</p><img src='{html.escape(image, quote=True)}'>")
        rows.append("\n".join(block))
    page = out / "index.html"
    page.write_text("<!doctype html><meta charset=utf-8><title>GPUI shell scenario</title><style>body{font:14px system-ui;"
                    "margin:24px;background:#f4f4f4}img{max-width:100%;display:block;margin:8px 0}"
                    ".problem{color:#b00}</style><h1>GPUI shell scenario</h1>" + "\n".join(rows))
    (out / "results.json").write_text(json.dumps(results, indent=1))
    return page


# MARK: - Main


# MARK: - Capture Area

# Capture… over the article: the gray page with its hint, Escape back to the page, then (pointer) a drag that
# outlines a part, which opens in the capture card over the gray page with the Send To menu, and Escape. The GPUI
# overlay and card are windows of their own over the page, so these steps capture each copy's windows composed.
CAPTURE_AREA_STEPS: list[dict] = [
    # From the fixture, as the sync steps before leave it: a lane can begin here.
    {"name": "capture-area-page-open", "seeded_profile": True, "keys": ["cmd", "l"], "settle": 0.8},
    {"name": "capture-area-page", "type": "openarc-parity.localhost:47731/article.html\n", "settle": 2.5},
    {"name": "capture-area", "menubar_press": "File > Capture…", "gpui_action": "openarc::CaptureArea",
     "capture": "window", "settle": 1.5, "composite": True},
    {"name": "capture-area-closed", "keys": ["escape"], "post": True, "settle": 1.0, "composite": True},
    {"name": "capture-area-outline-open", "menubar_press": "File > Capture…", "gpui_action": "openarc::CaptureArea",
     "capture": "window", "settle": 1.5, "composite": True, "pointer": True},
    {"name": "capture-area-card", "drag": "browser.capture-area", "at": [470, 70, 2, 2], "by": [360, 150],
     "settle": 2.0, "composite": True, "pointer": True},
    {"name": "capture-area-card-closed", "keys": ["escape"], "post": True, "settle": 1.0, "composite": True,
     "pointer": True},
]
SCENARIO.extend(CAPTURE_AREA_STEPS)


def capture_step_window(step: dict, copy: Copy, path: Path) -> Path:
    """The copy's window, or with `composite` its window with its other windows over it, as the screen shows them:
    the shell's overlays over a page, and the engine's own dialogs, are windows of their own."""
    if not step.get("composite"):
        return copy.capture(path)
    copy.capture(path)
    found = cua("list_windows", {"pid": copy.pid}).get("windows", [])
    main = next((w for w in found if w["window_id"] == copy.window), None)
    if main is None:
        return path
    mb = main["bounds"]
    base = Image.open(path).convert("RGBA")
    scale = base.width / mb["width"]
    # The copy's other windows on screen lie over its window (child windows); back to front, a larger z_index lying
    # further back.
    over = sorted((w for w in found if w["window_id"] != copy.window and w.get("is_on_screen")
                   and w.get("layer", 0) >= 0), key=lambda w: -w.get("z_index", 0))
    for index, window in enumerate(over):
        b = window["bounds"]
        # The engine's host window, and any other that covers the whole window, is no panel over it.
        if window.get("title") == "OpenArc Engine Host" or (b["width"] >= mb["width"] and b["height"] >= mb["height"]):
            continue
        if b["x"] >= mb["x"] + mb["width"] or b["y"] >= mb["y"] + mb["height"] or b["x"] + b["width"] <= mb["x"] \
                or b["y"] + b["height"] <= mb["y"]:
            continue
        layer_path = path.with_suffix(f".layer{index}.png")
        run(["/usr/sbin/screencapture", "-x", "-o", f"-l{window['window_id']}", str(layer_path)])
        if not layer_path.exists():
            continue
        layer = Image.open(layer_path).convert("RGBA")
        if layer.width > b["width"] * scale + 4:
            # A child window's capture can take in the window it hangs from too: keep the child's own part.
            left, top = min(b["x"], mb["x"]), min(b["y"], mb["y"])
            union = max(b["x"] + b["width"], mb["x"] + mb["width"]) - left
            unit = layer.width / union
            layer = layer.crop(tuple(round(value * unit) for value in (
                b["x"] - left, b["y"] - top, b["x"] - left + b["width"], b["y"] - top + b["height"])))
        layer = layer.resize((round(b["width"] * scale), round(b["height"] * scale)))
        base.alpha_composite(layer, (round((b["x"] - mb["x"]) * scale), round((b["y"] - mb["y"]) * scale)))
        layer_path.unlink()
        log(f"{copy.kind}: composed window {window['window_id']} at {b}")
    base.convert("RGB").save(path)
    return path


# MARK: - Today headings

# Tidy Tabs' headings over Today (Space 1): both copies start again from the fixture with the same two groups kept
# where the Mac app keeps them, as Tidy Tabs leaves them; the steps come last, so no other step sees the headings.
TODAY_HEADINGS = [("Colors", ["Orange", "Violet"]), ("Reading", ["A Long Article Title"])]
TODAY_HEADING_STEPS: list[dict] = [
    {"name": "today-headings", "today_groups": TODAY_HEADINGS, "settle": 1.0},
]
SCENARIO.extend(TODAY_HEADING_STEPS)


# MARK: - Max

# Max's features on the model of this Mac, on the fixture's `max/` pages: `max-setup` starts both copies again from
# the fixture with every feature on, behind a proxy that answers nothing, so Instant Links' searches load no search
# engine and no page leaves the Mac (a 5-Second Preview fetches the fixture's own page). Each step then plays its
# `max` actions in both copies, waits `settle` and compares the windows. The model words its answers afresh in each
# copy, so headings, titles and summaries may differ while their places and looks match.
MAX_FEATURES = ["tidyTabs", "instantLinks", "fiveSecondPreviews", "askOnPage", "tidyTabTitles", "tidyDownloads"]
MAX_TOPICS = ["pasta", "sourdough", "ramen", "lisbon", "kyoto", "reykjavik"]
MAX_STEPS: list[dict] = [
    {"name": "max-setup", "max": [["setup"]], "settle": 1.0, "together": False},
    # Tidy Today Tabs with six topics in Today: the divider's line turns into the moving wave, Tidy shown beside it;
    # then the tabs under the model's headings.
    {"name": "max-tidy-wave", "max": [*[["open", f"max/{topic}.html"] for topic in MAX_TOPICS],
                                      ["wait", 2], ["command", "tidyTodayTabs"]], "settle": 0.5, "still": False},
    {"name": "max-tidy-done", "max": [["wait", 25]], "settle": 1.0},
    # Tidy Tab Titles: Lisbon pinned gets a shorter title, and "Double-click to rename" under it for 3 s.
    {"name": "max-pin-title", "max": [["select", "Three Days"], ["pin", "Three Days"], ["wait", 2.5]],
     "settle": 0, "still": False},
    {"name": "max-pin-title-done", "max": [["wait", 4]], "settle": 1.0},
    # Ask on Page: a question in Find offers "Ask about this page" under it; Command-Return writes the answer.
    {"name": "max-ask-row", "max": [["menukey", "cmd+f"], ["wait", 1], ["type", "how much is a tram ticket"]],
     "settle": 1.5},
    {"name": "max-ask-answer", "max": [["post", "cmd+return"], ["wait", 15]], "settle": 1.0},
    {"name": "max-ask-closed", "max": [["post", "escape"]], "settle": 1.0},
    # A 5-Second Preview: Shift held on a link, the card loading, then its summary; Escape closes it.
    {"name": "max-preview-loading", "max": [["open", "max/links.html"], ["select", "Reading List"], ["wait", 1],
                                            ["hover", "#lisbon"], ["wait", 0.8], ["flags", "shift"], ["wait", 1]],
     "settle": 0, "still": False},
    {"name": "max-preview", "max": [["wait", 10]], "settle": 0.5},
    {"name": "max-preview-closed", "max": [["flags", ""], ["post", "escape"]], "settle": 1.0},
    # The link status pill: the address of the link under the pointer at the page's bottom leading corner, 0.45 s
    # after the pointer rests on it (no preview: no Shift, and the page is not a search's); it fades when the pointer
    # leaves the links.
    {"name": "link-status", "max": [["hover", "#kyoto"], ["wait", 1]], "settle": 0.5},
    {"name": "link-status-gone", "max": [["hover", "h1"], ["wait", 0.6]], "settle": 0.5},
    # Tidy Downloads: a finished download gets a clearer name, the card above the sidebar's footer; Undo puts the
    # old name back.
    {"name": "max-download", "max": [["open", "max/download.html"], ["wait", 4]], "settle": 0.5, "still": False},
    {"name": "max-download-undo", "max": [["press", "browser.max.download-rename.undo"]], "settle": 1.0},
    # Instant Links: Shift-Return on a search opens a blank tab at the top of Today at once, then each search the
    # model plans in a tab of its own (here the proxy's error page).
    {"name": "max-instant-blank", "max": [["menukey", "cmd+t"], ["wait", 1],
                                          ["type", "best ramen recipes and kyoto travel tips"], ["wait", 1],
                                          ["post", "shift+return"], ["wait", 0.6]], "settle": 0, "still": False},
    {"name": "max-instant", "max": [["wait", 15]], "settle": 1.0},
]
SCENARIO.extend(MAX_STEPS)


def max_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """Plays a Max step's actions in both copies at once, then compares the windows. One copy after the other, the
    first one's state ran ahead by the second one's waits: its Tidy Downloads card gone (8 s) before the capture and
    Undo, its preview loaded and its Tidy Tabs done, the agent's pill left only in the second one."""
    notes = {}
    if step.get("together", True):
        def play_copy(copy: Copy) -> None:
            notes[copy.kind] = max_actions(step["max"], copy)

        threads = [threading.Thread(target=play_copy, args=(copy,)) for copy in copies]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
    else:
        for copy in copies:
            notes[copy.kind] = max_actions(step["max"], copy)
    pause(step.get("settle", 1.0))
    if step.get("still", True):
        settle_both(copies, out / f"{step['name']}.settle")
    shots = {copy.kind: copy.capture(out / f"{step['name']}.{copy.kind}.png") for copy in copies}
    result = {"name": step["name"], **compare(step["name"], shots["gpui"], out)}
    if any(notes.values()):
        result["notes"] = notes
    return result


def max_actions(actions: list, copy: Copy) -> str:
    """One copy's part of a Max step; what it saw worth noting (the download folder after Undo)."""
    noted = ""

    def agent(*arguments: str) -> str:
        process = agent_command(copy, "--json", *arguments)
        try:
            output, _ = process.communicate(timeout=60)
        except subprocess.TimeoutExpired:
            # `open` of a page that only offers a download waited past a minute in both copies: the step goes on.
            process.kill()
            process.communicate()
            log(f"The {copy.kind} copy's `openarc {' '.join(arguments)}` gave no answer in 60 s")
            return ""
        return output

    def tab_id(prefix: str) -> str | None:
        listing = json.loads(agent("tabs") or "[]")
        tabs = listing.get("tabs", listing) if isinstance(listing, dict) else listing
        return next((tab["id"] for tab in tabs if (tab.get("title") or "").startswith(prefix)), None)

    for verb, *arguments in actions:
        argument = arguments[0] if arguments else ""
        if verb == "setup":
            copy.stop()
            copy.restore_profile()
            data = json.dumps({"enabledFeatures": MAX_FEATURES, "enablesFutureFeatures": False,
                               "knownFeatures": MAX_FEATURES}).encode().hex()
            run(["/usr/bin/defaults", "write", copy.bundle_id, "browser.settings.max", "-data", data])
            copy.launch(extra=["--proxy-server=127.0.0.1:9", "--proxy-bypass-list=<-loopback>;127.0.0.1;*.localhost"])
            copy.find_window()
            wait_until(lambda: agent("status").strip().startswith("{"), 60, 0.5)
            pause(4)
            copy.place()
            copy.elements("browser.sidebar.")
        elif verb == "open":
            agent("open", Pages.url(argument))
        elif verb == "command":
            agent("command", argument)
        elif verb in ("select", "pin"):
            tab = tab_id(argument)
            if tab:
                agent(verb, tab)
        elif verb == "hover":
            agent("hover", argument)
        elif verb == "menukey":
            copy.keys(argument.split("+"))
        elif verb == "post":
            copy.keys(argument.split("+"), post=True)
        elif verb == "type":
            copy.type(argument)
        elif verb == "flags":
            run([str(BIN / "ax"), "flags", str(copy.pid), argument])
            note_own_input()
        elif verb == "press":
            copy.press(argument)
            pause(0.5)
            noted = ", ".join(sorted(path.name for path in copy.downloads().iterdir()))
        elif verb == "wait":
            pause(float(argument))
    return noted


def today_groups_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """Quits both copies, puts the fixture's session back with the step's headings over Space 1's Today tabs (found
    by title in the fixture), and starts them again."""
    database = FIXTURE / "Session" / "OpenArc.sqlite"
    with sqlite3.connect(f"file:{database}?mode=ro", uri=True) as connection:
        tabs = connection.execute(
            "SELECT id, page_title FROM browser_tabs WHERE placement = 'temporary' AND space_id = 'default-space'"
        ).fetchall()
    groups = []
    for index, (title, prefixes) in enumerate(step["today_groups"]):
        ids = [tab_id for prefix in prefixes for tab_id, page_title in tabs if (page_title or "").startswith(prefix)]
        groups.append({"id": f"PARITY-HEADING-{index}", "spaceID": "default-space", "title": title,
                       "tabSyncIDs": ids})
    data = json.dumps(groups, separators=(",", ":")).encode().hex()
    for copy in copies:
        copy.stop()
        copy.restore_profile()
        run(["/usr/bin/defaults", "write", copy.bundle_id, f"browser.max.todayGroups.Default.{copy.suffix}", "-data",
             data])
    for copy in copies:
        copy.launch()
        copy.find_window()
    pause(6)
    for copy in copies:
        copy.place()
        copy.elements("browser.sidebar.")
    pause(step.get("settle", 1.0))
    settle_both(copies, out / f"{step['name']}.settle")
    shots = {copy.kind: copy.capture(out / f"{step['name']}.{copy.kind}.png") for copy in copies}
    return {"name": step["name"], **compare(step["name"], shots["gpui"], out)}


# MARK: - Agents

# An agent driving each copy through the copy's own `openarc` and socket. The first request asks the person (the alert
# over every app, answered Allow); an action in the page shows the pill naming the agent at the top of the page, which
# fades 4 s after the last one.
AGENT_STEPS: list[dict] = [
    {"name": "agent-consent", "agent": "consent", "settle": 1.0},
    {"name": "agent-presence", "agent": "presence", "settle": 0.8},
    {"name": "agent-presence-gone", "agent": "wait", "settle": 5.0},
    {"name": "agent-heading", "agent": "run", "args": ["open", "PAGE:violet.html?agent=1"],
     "session": "chat-sidebar", "agents_heading": True},
    {"name": "agent-handoff", "agent": "run", "args": ["handoff"],
     "session": "chat-sidebar", "agents_heading": False},
]
SCENARIO.extend(AGENT_STEPS)
# What agents reach beyond pages, run by name after `agent-consent`: the same answers in both copies (`answers`
# compares them as JSON, `keep` the fields it compares), and the windows after a Split View, a command, the command
# bar and an upload.
AGENT_BROWSER_STEPS: list[dict] = [
    {"name": "agent-bookmarks", "agent": "answers", "args": ["bookmarks", "--json"]},
    {"name": "agent-bookmarks-query", "agent": "answers", "args": ["bookmarks", "green", "--json"]},
    {"name": "agent-commandbar", "agent": "answers", "args": ["commandbar", "gr", "--json"], "keep": ["results"],
     "capture": True, "settle": 1.5},
    {"name": "agent-commandbar-closed", "agent": "run", "args": ["commandbar", "--close"], "settle": 0.8},
    {"name": "agent-commands", "agent": "commands", "show": ["stopLoading", "goBack", "goForward", "reload"]},
    # While a page loads (slow.html held for 20 s): Stop Loading available, Go Back with the page left behind.
    {"name": "agent-commands-loading-start", "agent": "run",
     "args": ["eval", "setTimeout(() => location.href = '/slow.html?s=20', 0); 1"], "settle": 0.5},
    {"name": "agent-commands-loading", "agent": "commands", "show": ["stopLoading", "goBack", "goForward", "reload"]},
    {"name": "agent-command", "agent": "run", "args": ["command", "toggleSidebar"], "settle": 1.2},
    {"name": "agent-command-back", "agent": "run", "args": ["command", "toggleSidebar"], "settle": 1.2},
    {"name": "agent-split", "agent": "run", "args": ["split", "PAGE:blue.html"], "settle": 2.0},
    {"name": "agent-split-closed", "agent": "run", "args": ["command", "separateSplitView"], "settle": 1.2},
    {"name": "agent-upload-page", "agent": "run", "args": ["open", "PAGE:upload.html"], "settle": 1.5},
    {"name": "agent-upload", "agent": "run", "args": ["upload", "#drop", "PAGE_FILE:chart.png"], "settle": 1.0},
    {"name": "agent-upload-label", "agent": "run", "args": ["upload", "#pick", "PAGE_FILE:pixel.gif"],
     "settle": 1.0},
]
SCENARIO.extend(AGENT_BROWSER_STEPS)
# In a Split View the focused pane's tools lie in its pane, under its bar (run by name after `agent-consent`, which the
# scenario runs first).
DEVTOOLS_SPLIT_STEPS: list[dict] = [
    {"name": "devtools-split", "agent": "run", "args": ["split", "PAGE:blue.html"], "settle": 2.0},
    {"name": "devtools-split-open", **DEVTOOLS, "settle": 3.0},
    {"name": "devtools-split-closed", **DEVTOOLS, "settle": 2.0},
    {"name": "devtools-split-separated", "agent": "run", "args": ["command", "separateSplitView"], "settle": 1.2},
]
SCENARIO.extend(DEVTOOLS_SPLIT_STEPS)
# Commands of the command list no menu shows (run by name after `agent-consent`): their availability, Mute All Tabs
# and Unmute All Tabs, Show iPhone Tabs (the Library's Mobile section), Add Split View on the left (the command bar,
# then the page left of the shown one), and Translate Page on a German page.
LIST_COMMAND_STEPS: list[dict] = [
    {"name": "list-commands", "agent": "commands",
     "show": ["translatePage", "muteAllTabs", "unmuteAllTabs", "showMobileTabs", "addLeftSplit"]},
    {"name": "list-mute-all", "agent": "run", "args": ["command", "muteAllTabs"], "settle": 1.0},
    {"name": "list-mute-all-state", "agent": "commands", "show": ["muteAllTabs", "unmuteAllTabs"]},
    {"name": "list-unmute-all", "agent": "run", "args": ["command", "unmuteAllTabs"], "settle": 1.0},
    {"name": "list-mobile-tabs", "agent": "run", "args": ["command", "showMobileTabs"], "settle": 1.5},
    {"name": "list-mobile-tabs-closed", "keys": ["escape"], "settle": 1.0},
    {"name": "list-left-split", "agent": "run", "args": ["command", "addLeftSplit"], "settle": 1.0},
    {"name": "list-left-split-typed", "type": "openarc-parity.localhost:47731/blue.html", "settle": 0.5},
    {"name": "list-left-split-open", "keys": ["return"], "settle": 2.0},
    {"name": "list-left-split-closed", "agent": "run", "args": ["command", "separateSplitView"], "settle": 1.2},
    {"name": "list-translate-page", "agent": "run", "args": ["navigate", "PAGE:german.html"], "settle": 1.5},
    {"name": "list-translate", "agent": "run", "args": ["command", "translatePage"], "settle": 8.0},
]
SCENARIO.extend(LIST_COMMAND_STEPS)
# The German page offers translation below the sidebar address or beside the toolbar's site controls.
# Press once to translate the page in place and again to show the original.
TRANSLATION_OFFER_STEPS: list[dict] = [
    {"by_name": True, "name": "translate-offer", "agent": "run", "args": ["navigate", "PAGE:german.html"], "settle": 2.5},
    {"by_name": True, "name": "translate-offer-translated", "press": "browser.site.translate", "settle": 8.0},
    {"by_name": True, "name": "translate-offer-original", "press": "browser.site.translate", "settle": 3.0},
]
SCENARIO.extend(TRANSLATION_OFFER_STEPS)
# A live calendar (run by name): the pinned Green tab becomes a Google Calendar tab whose private address is the
# fixture's calendar.ics (a meeting all day long with a Meet call); its row names the meeting, says Now and shows
# Join, which opens the call in a tab; ⌃⌘J joins it again.
LIVE_CALENDAR_STEPS: list[dict] = [
    {"by_name": True, "name": "calendar-row", "relaunch_defaults": {
        "browser.settings.calendarFeeds":
            json.dumps({"fixture-calendar": f"http://{HOST}:{PORT}/calendar.ics"}, separators=(",", ":")),
        "browser.settings.meetingReminder": "off"},
     "relaunch_sql": [
         "update browser_tabs set id = 'fixture-calendar', "
         "url_string = 'https://calendar.google.com/calendar/u/0/r', "
         "pinned_url_string = 'https://calendar.google.com/calendar/u/0/r', page_title = 'Google Calendar' "
         "where url_string like '%/green.html'"],
     "settle": 5.0},
    {"by_name": True, "name": "calendar-join-hover", "hover": "browser.sidebar.calendar-join.", "label": "Join",
     "wait": 0.3, "pointer": True},
    {"by_name": True, "name": "calendar-join", "press": "browser.sidebar.calendar-join.", "label": "Join", "settle": 3.0},
    {"by_name": True, "name": "calendar-join-shortcut", "keys": ["ctrl", "cmd", "j"], "settle": 2.0},
    {"by_name": True, "name": "calendar-join-keycode", "front": True, "keycode": "ctrl+cmd+j", "settle": 2.0},
    # The Favorite shows the countdown to B. Join and the shortcut both open ddd-eeee-fff, never A.
    {"by_name": True, "name": "calendar-favorite", "relaunch_defaults": {
        "browser.settings.calendarFeeds":
            json.dumps({"fixture-favorite": f"http://{HOST}:{PORT}/calendar-overlap.ics"}, separators=(",", ":")),
        "browser.settings.meetingReminder": "off"},
     "relaunch_sql": [
         "update browser_tabs set id = 'fixture-favorite', "
         "url_string = 'https://calendar.google.com/calendar/u/0/r', "
         "pinned_url_string = 'https://calendar.google.com/calendar/u/0/r', page_title = 'Google Calendar' "
         "where placement = 'app' and url_string like '%/red.html'"],
     "settle": 5.0},
    {"by_name": True, "name": "calendar-favorite-join", "press": "browser.sidebar.calendar-join.", "label": "Join",
     "settle": 3.0},
    {"by_name": True, "name": "calendar-favorite-shortcut", "keys": ["ctrl", "cmd", "j"], "settle": 2.0},
    {"by_name": True, "name": "calendar-favorite-keycode", "front": True, "keycode": "ctrl+cmd+j", "settle": 2.0},
]
SCENARIO.extend(LIVE_CALENDAR_STEPS)
# View ▸ Add Add-on to WebKit Pages on an AMO add-on's page (run by name after `agent-consent`; it reads AMO): the
# prompt with the add-on's icon, what it can do, Add and Cancel; Escape cancels it, installing nothing.
WEBKIT_ADDON_STEPS: list[dict] = [
    {"name": "webkit-addon-page", "agent": "run",
     "args": ["navigate", "https://addons.mozilla.org/en-US/firefox/addon/darkreader/"], "settle": 4.0},
    # The prompt is a sheet on the window in both, a window of its own over it.
    {"name": "webkit-addon-prompt", "menubar_press": "View > Add Add-on to WebKit Pages",
     "gpui_action": "openarc::AddAddonToWebKitPages", "capture": "window", "composite": "both", "settle": 8.0},
    {"name": "webkit-addon-cancelled", "keys": ["escape"], "settle": 1.0},
]
SCENARIO.extend(WEBKIT_ADDON_STEPS)
# Today tabs archived by themselves (run by name, with --pointer): Violet last shown long ago, Temporary Tabs at
# 12 hours; started again in the background it stays, and each copy brought to the front archives it, as a window
# coming forward looks for expired tabs.
AUTO_ARCHIVE_STEPS: list[dict] = [
    {"name": "auto-archive-ready", "relaunch_defaults": {}, "relaunch_sql": [
        "update browser_tabs set last_activity_timestamp = 1000 where url_string like '%/violet.html'",
        "insert or replace into browser_preferences (key, value) values "
        "('browser.settings.temporaryTabLifetime', '12h')"], "settle": 3.0},
    {"name": "auto-archive", "activate": True, "keys": ["escape"], "pointer": True, "settle": 2.0},
]
SCENARIO.extend(AUTO_ARCHIVE_STEPS)
# Settings' Peek for links from pinned tabs to other sites (run by name): the pinned Green tab goes to a page of its
# own site with a link to another one (127.0.0.1), and the link clicked opens in Peek, the tab keeping its page. With
# OPENARC_PARITY_ENGINE=webkit the shell's own pages ask too.
PINNED_PEEK_STEPS: list[dict] = [
    {"name": "pinned-peek-ready", "seeded_profile": True, "relaunch_defaults": {"browser.settings.peeksLinksToOtherSites": True},
     "settle": 2.0},
    {"name": "pinned-peek-consent", "agent": "consent", "settle": 1.0},
    {"name": "pinned-peek-page", "agent": "run", "args": ["navigate", "PAGE:other-site.html"], "settle": 1.5},
    # What the page holds (run by name): its address, its loading state and its title.
    {"name": "pinned-peek-read", "agent": "run", "keep_output": True, "settle": 0.5,
     "args": ["eval", "JSON.stringify([location.href, document.readyState, document.title])"]},
    {"name": "pinned-peek", "agent": "run", "args": ["click", "#away"], "settle": 2.5},
    # The link clicked by the real pointer (run with --pointer), for pages the agent can't click.
    {"name": "pinned-peek-click", "click": "", "at": [700, 400, 90, 30], "pointer": True, "settle": 2.5},
    # The link clicked in the background (cua-driver's click into the window, no pointer moved), for WebKit pages,
    # which take no keys while their copy is in the background.
    {"name": "pinned-peek-bgclick", "windows": "click_at", "from_right": [535, 415], "settle": 2.5},
    # The link from the keyboard, as a person's Tab and Return: no pointer, and no DevTools session asked.
    {"name": "pinned-peek-tab", "keys": ["tab"], "settle": 0.8},
    {"name": "pinned-peek-enter", "keys": ["return"], "settle": 2.5},
    # Another tab shown puts the card away: Green's row, titled by its page now, shows the card's site in the Peek
    # badge; the row again brings the card back.
    {"name": "pinned-peek-badge", "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.5},
    {"name": "pinned-peek-again", "press": "browser.sidebar.tab.", "label": "Other Site", "settle": 1.5},
]
SCENARIO.extend(PINNED_PEEK_STEPS)
# The same from a WebKit tab beside the active Chromium engine (run by name, with --pointer): the fixture's site is
# set to open in WebKit (`siteEngines`), so the pinned Green tab's page of that site is a WebKit page whose link to
# another site asks for Peek, as the Chromium pages' do.
PINNED_PEEK_WEBKIT_STEPS: list[dict] = [
    {"name": "webkit-peek-ready", "by_name": True,
     "relaunch_defaults": {"browser.settings.peeksLinksToOtherSites": True,
                           "browser.settings.siteEngines": {f"http://{HOST}:{PORT}": "webkit"}},
     "settle": 2.0},
    {"name": "webkit-peek-consent", "by_name": True, "agent": "consent", "settle": 1.0},
    {"name": "webkit-peek-page", "by_name": True, "agent": "run", "args": ["navigate", "PAGE:other-site.html"],
     "settle": 2.5},
    {"name": "webkit-peek-click", "by_name": True, "click": "", "at": [700, 400, 90, 30], "pointer": True,
     "settle": 2.5},
    # The same link clicked in the background (cua-driver's click into the window, no pointer moved).
    {"name": "webkit-peek-bgclick", "by_name": True, "windows": "click_at", "from_right": [535, 415], "settle": 2.5},
    {"name": "webkit-peek-badge", "by_name": True, "press": "browser.sidebar.tab.", "label": "Orange", "settle": 1.5},
    {"name": "webkit-peek-again", "by_name": True, "press": "browser.sidebar.tab.", "label": "Other Site", "settle": 1.5},
]
SCENARIO.extend(PINNED_PEEK_WEBKIT_STEPS)
# A WebKit add-on's update (run by name with OPENARC_PARITY_ENGINE=webkit; it reads AMO): Dark Reader recorded at
# 4.0 and never checked in both profiles; as the first WebKit page runs the profile's extensions the copy finds a
# newer version on AMO and installs it. `relaunch_files` writes the record; the run's report lists each copy's.
ADDON_RECORD = json.dumps([{
    "allowsPrivateBrowsing": False, "baseHost": "parity-dark-reader", "directory": "ParityDarkReader",
    "grantedMatchPatterns": [], "grantedPermissions": ["storage"], "id": "addon@darkreader.org",
    "installedAt": "2026-01-01T00:00:00Z", "isEnabled": True, "lastUpdateCheck": "2026-01-01T00:00:00Z",
    "name": "Dark Reader", "siteAccess": {"requested": {}}, "source": "firefoxAddons",
    "storeIdentifier": "darkreader", "unsupportedFeatures": [], "version": "4.0"}])
WEBKIT_ADDON_UPDATE_STEPS: list[dict] = [
    {"name": "webkit-addon-update", "relaunch_defaults": {},
     "relaunch_files": {"CEF-{suffix}/Default/WebKit Extensions/extensions.json": ADDON_RECORD}, "settle": 20.0},
]
SCENARIO.extend(WEBKIT_ADDON_UPDATE_STEPS)
# Edit ▸ Highlight Selection on the article (its first paragraph selected by the agent interface, after
# `agent-consent`): the text marked, the note at the window's corner; Archive ▸ Back to Search Results on a tab whose
# history has no results page says so in the same place. Run by name: each run adds to the article's note.
PAGE_NOTE_STEPS: list[dict] = [
    {"name": "highlight-page", "agent": "run", "args": ["open", "PAGE:article.html"], "settle": 2.0},
    {"name": "highlight-selected", "agent": "run",
     "args": ["eval", "getSelection().selectAllChildren(document.querySelectorAll('p')[1]); 1"], "settle": 0.5},
    {"name": "highlight", "menubar_press": "Edit > Highlight Selection", "gpui_action": "openarc::HighlightSelection",
     "capture": "window", "settle": 0.8},
    {"name": "highlight-nothing", "menubar_press": "Edit > Highlight Selection",
     "gpui_action": "openarc::HighlightSelection", "capture": "window", "settle": 0.8},
    {"name": "back-to-search-page", "agent": "run", "args": ["navigate", "PAGE:gray.html"], "settle": 1.5},
    {"name": "back-to-search-none", "menubar_press": "Archive > Back to Search Results",
     "gpui_action": "openarc::BackToSearchResults", "capture": "window", "settle": 0.8},
    # View ▸ Hide Distracting Items: zapping starts with its hint at the corner, then stops.
    {"name": "hide-items", "menubar_press": "View > Hide Distracting Items",
     "gpui_action": "openarc::HideDistractingItems", "capture": "window", "settle": 1.0},
    {"name": "hide-items-done", "menubar_press": "View > Hide Distracting Items",
     "gpui_action": "openarc::HideDistractingItems", "capture": "window", "settle": 4.5},
]
SCENARIO.extend(PAGE_NOTE_STEPS)
# Links another app opens with the copies: in the small window (Settings' default for links from other apps), or,
# with that off from launch, as a new tab of the browser window. Run each by name, in runs of their own.
LINK_STEPS: list[dict] = [
    {"name": "link-small-window", "open_link": "teal.html", "settle": 3.0},
    {"name": "link-new-tab", "open_link": "violet.html", "launch_defaults": {"browser.settings.littleArcEnabled": False},
     "settle": 3.0},
    # A link that starts the app: both copies quit, then start with it, the small window off.
    {"name": "link-starts-app", "relaunch_defaults": {"browser.settings.littleArcEnabled": False},
     "relaunch_urls": ["violet.html"], "settle": 4.0},
]
SCENARIO.extend(LINK_STEPS)
# A settings page (openarc://settings) is a page like any other, a view of the window: over it the sidebar hides and
# shows as one piece with the page's edge following, a hidden one floats out under the pointer on the window's edge
# and goes once the pointer has left, and the window controls light up together. The close button of a row under
# the pointer shows its own tooltip, not the row's. Run by name, in a run of their own.
SETTINGS_PAGE_STEPS: list[dict] = [
    {"name": "settings-page-open", "keys": ["cmd", "t"], "settle": 0.8},
    {"name": "settings-page", "type": "openarc://settings/\n", "settle": 3.0},
    {"name": "settings-controls-hover", "hover": "browser.window.control.", "wait": 0.8, "pointer": True},
    {"name": "close-tooltip", "hover": "browser.sidebar.tab.", "label": "Orange", "inside": 194, "wait": 1.6,
     "pointer": True},
    # The whole window carries the progress: the page's edge is too dark on a dark settings page to follow by a line.
    {"name": "settings-sidebar-hide", "keys": ["cmd", "s"], "record": 0.9},
    {"name": "settings-hover-sidebar", "hover": "", "at": [0, 400, 8, 20], "inside": 3, "wait": 0.8,
     "whole_window": True, "pointer": True},
    # Parking outside the window skips the page's mouse move. Move onto the page to dismiss the sidebar.
    {"name": "settings-hover-sidebar-away", "hover": "", "at": [700, 400, 8, 20], "wait": 1.5,
     "whole_window": True, "pointer": True},
    {"name": "settings-sidebar-show", "keys": ["cmd", "s"], "record": 0.9},
    {"name": "settings-page-closed", "keys": ["cmd", "w"], "settle": 1.0},
]
SCENARIO.extend(SETTINGS_PAGE_STEPS)
# The regression journeys through the copy's own `openarc ui`. Each closes the tabs there are, so nothing follows them.
SCENARIO.extend({"name": name, "journey": name.removeprefix(journeys.STEP), "seeded_profile": index == 0}
                for index, name in enumerate(journeys.names()))
# The variables a coding agent's session comes from (`core_agent_cli_session`): without them a command goes to the tab
# the person looks at.
AGENT_SESSION_VARIABLES = ("OPENARC_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", "T3CODE_THREAD_ID",
                           "CURSOR_TRACE_ID")


def agent_cli(copy: Copy) -> Path:
    return copy.app / "Contents" / "Resources" / "bin" / "openarc"


def agent_command(copy: Copy, *arguments: str, session: str | None = None) -> subprocess.Popen:
    """The copy's own `openarc` on the copy's own socket, never the person's."""
    environment = {key: value for key, value in os.environ.items() if key not in AGENT_SESSION_VARIABLES}
    if session:
        environment["OPENARC_SESSION"] = session
    environment["OPENARC_AGENT_SOCKET"] = copy.agent_socket()
    return subprocess.Popen([str(agent_cli(copy)), *arguments], env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True)


def sign_out(copy: Copy) -> bool:
    """Signs the copy out from Settings ▸ Accounts, shown, by its Sign Out button; true once the sign-in field shows.
    The session lives in the copy's keychain item, which the profile restore leaves alone: a step that stopped before
    signing out leaves the next account step signed in to an account the new server's empty database lacks, whose
    shares then fail as signed out."""
    if copy.elements("browser.settings.account.sign-out"):
        copy.press("browser.settings.account.sign-out")
    return bool(wait_until(lambda: not copy.elements("browser.settings.account.sign-out"), 8, 0.5))


def enter_email(copy: Copy) -> None:
    """Accounts, signed out, shows the ways to sign in: Sign In with Email brings the address's field."""
    if not copy.elements("browser.settings.account.email") and wait_until(
            lambda: copy.press("browser.settings.account.continue-with-email"), 8, 0.5):
        wait_until(lambda: copy.elements("browser.settings.account.email"), 8, 0.5)


def signed_out_first(copies: tuple[Copy, ...], result: dict, restart, out: Path, name: str) -> None:
    """Each copy starts the step's sign-in signed out. A session a stopped step left behind is signed out, and the
    copy starts again from the fixture by `restart`: showing Accounts with that session bound the profile to its
    account, which the new server's account would be refused as another's. Accounts shows again after."""
    restarted = []
    for copy in copies:
        if not copy.elements("browser.settings.account.sign-out"):
            continue
        if not sign_out(copy):
            result[f"{copy.kind}_problem"] = "still signed in from an earlier step"
            continue
        log(f"The {copy.kind} copy was still signed in from an earlier step: signed out, from the fixture again")
        # What Accounts says after, an error of the keychain's included.
        window = settings_window(copy)
        if window:
            capture_settings(copy, window, out / f"{name}-signed-out.{copy.kind}.png")
        copy.stop()
        copy.restore_profile()
        restart(copy)
        restarted.append(copy)
    if restarted:
        opened = settings_step({"name": f"{name}-open", "settings": "Accounts", "settle": 2.0}, copies, out)
        result.update({key: value for key, value in opened.items() if key.endswith("_problem")})


def account_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    server = AccountServer()
    try:
        for copy in copies:
            copy.stop()
            copy.launch(env={"OPENARC_SYNC_BASE_URL": AccountServer.url()})
            copy.window = wait_until(copy.find_window, 30, 0.5)
        settings = {"name": f"{name}-open", "settings": "Accounts", "settle": 2.0}
        opened = settings_step(settings, copies, out)
        result.update({key: value for key, value in opened.items() if key.endswith("_problem")})

        def restart(copy: Copy) -> None:
            copy.launch(env={"OPENARC_SYNC_BASE_URL": AccountServer.url()})
            copy.window = wait_until(copy.find_window, 30, 0.5)

        signed_out_first(copies, result, restart, out, name)
        for copy in copies:
            enter_email(copy)

        def press(copy: Copy, identifier: str) -> None:
            if not wait_until(lambda: copy.press(identifier), 8, 0.5):
                result[f"{copy.kind}_problem"] = f"no {identifier}"

        for field, text, button in (("email", ACCOUNT_EMAIL, "send-code"), ("code", ACCOUNT_CODE, "sign-in-with-code")):
            for copy in copies:
                act({"focus": f"browser.settings.account.{field}", "type": text}, copy)
                press(copy, f"browser.settings.account.{button}")
            pause(2.0)
        for copy in copies:
            press(copy, "browser.settings.account.sync")
        pause(step.get("settle", 1.5))
        shots = {}
        for copy in copies:
            window = settings_window(copy)
            if window:
                path = out / f"{name}.{copy.kind}.png"
                capture_settings(copy, window, path)
                shots[copy.kind] = path
        if len(shots) == len(copies):
            result.update(compare(name, shots["gpui"], out))
        else:
            result["differs"] = 1.0
        # The session leaves the copies' keychain items again.
        for copy in copies:
            if not sign_out(copy):
                result[f"{copy.kind}_problem"] = "did not sign out"
    finally:
        server.close()
        # The profiles stay linked to this server's account after signing out: the next steps (`sync` signs in to
        # another account) start from the fixture again, without the account server.
        for copy in copies:
            copy.stop()
            copy.restore_profile()
        for copy in copies:
            copy.launch()
            copy.find_window()
        pause(6)
        for copy in copies:
            copy.place()
    return result


def sync_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    # Two clients of one account: the run's copy and its peer, which makes what the copy then pulls.
    (gpui,), peer = copies, Copy("peer")
    if not peer.app.exists():
        return {"name": name, "skipped": "no peer copy: run `parity.py prepare APP` again"}
    peer.reset_defaults()
    peer.restore_profile()
    run_copies, copies = copies, (peer, gpui)
    server = SyncServer()

    def start(copy: Copy) -> None:
        copy.stop()
        copy.launch(env={"OPENARC_SYNC_BASE_URL": SyncServer.url()})
        copy.window = wait_until(copy.find_window, 30, 0.5)

    def press(copy: Copy, identifier: str) -> None:
        if not wait_until(lambda: copy.press(identifier), 8, 0.5):
            result[f"{copy.kind}_problem"] = f"no {identifier}"

    def agent(copy: Copy, *arguments: str) -> str:
        process = agent_command(copy, *arguments)
        try:
            output, _ = process.communicate(timeout=60)
        except subprocess.TimeoutExpired:
            process.kill()
            process.communicate()
            result[f"{copy.kind}_problem"] = f"openarc {' '.join(arguments)} gave no answer in 60 s"
            return ""
        return output

    try:
        for copy in copies:
            start(copy)
        opened = settings_step({"name": f"{name}-open", "settings": "Accounts", "settle": 2.0}, copies, out)
        result.update({key: value for key, value in opened.items() if key.endswith("_problem")})
        signed_out_first(copies, result, start, out, name)
        # One copy at a time, each with the code mailed to it.
        for copy in copies:
            mailed = len(server.codes())
            enter_email(copy)
            act({"focus": "browser.settings.account.email", "type": SYNC_EMAIL}, copy)
            press(copy, "browser.settings.account.send-code")
            codes = wait_until(lambda: (codes := server.codes()) and len(codes) > mailed and codes, 20, 0.5)
            if not codes:
                result[f"{copy.kind}_problem"] = "no sign-in code came"
                continue
            act({"focus": "browser.settings.account.code", "type": codes[-1]}, copy)
            press(copy, "browser.settings.account.sign-in-with-code")
            pause(2.0)
        agent(peer, "space", "new", SYNC_SPACE)
        agent(peer, "open", f"http://{HOST}:{PORT}/article.html")
        agent(peer, "pin")
        # The copy pulls every 15 s; then the peer pulls once more, so both lines show one minute.
        if not wait_until(lambda: SYNC_SPACE in agent(gpui, "spaces"), 60, 2):
            result["gpui_problem"] = "the synced Space did not arrive"
        pause(16)
        shots = {}
        for copy in copies:
            window = settings_window(copy)
            if window:
                path = out / f"{name}-account.{copy.kind}.png"
                capture_settings(copy, window, path)
                shots[copy.kind] = path
        if len(shots) == len(copies):
            result["account"] = compare(f"{name}-account", shots["gpui"], out)
        # The browser windows without Settings over them, on the synced Space and its pinned page.
        for copy in copies:
            start(copy)
        pause(6)
        for copy in copies:
            copy.place()
            agent(copy, "space", "select", SYNC_SPACE)
            # `tabs` lists "id<TAB>title<TAB>address", the shown tab marked with "*".
            pinned = [line.split("\t")[0].strip(" *") for line in agent(copy, "tabs").splitlines()
                      if line.rstrip().endswith("/article.html")]
            if pinned:
                agent(copy, "select", pinned[-1])
        pause(step.get("settle", 2.0))
        settle_both(copies, out / f"{name}.settle")
        shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        # Both sign out, and the next steps start from the fixture again.
        settings_step({"name": f"{name}-close", "settings": "Accounts", "settle": 1.5}, copies, out)
        for copy in copies:
            if not sign_out(copy):
                result[f"{copy.kind}_problem"] = "did not sign out"
    finally:
        server.close()
        for copy in copies:
            copy.stop()
            copy.restore_profile()
        for copy in run_copies:
            copy.launch()
            copy.find_window()
        pause(6)
        for copy in run_copies:
            copy.place()
    return result


def share_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    server = SyncServer()

    def start(copy: Copy) -> None:
        copy.stop()
        copy.launch(env={"OPENARC_SYNC_BASE_URL": SyncServer.url()})
        copy.window = wait_until(copy.find_window, 30, 0.5)

    def press(copy: Copy, identifier: str) -> None:
        if not wait_until(lambda: copy.press(identifier), 8, 0.5):
            result[f"{copy.kind}_problem"] = f"no {identifier}"

    def windows(copy: Copy) -> set:
        return {w["window_id"] for w in cua("list_windows", {"pid": copy.pid}).get("windows", [])}

    def sheet(copy: Copy, known: set) -> dict | None:
        """The alert sheet that came after `known`: a window of its own, narrower than Settings."""
        def found() -> dict | None:
            listed = cua("list_windows", {"pid": copy.pid}).get("windows", [])
            return next((w for w in listed if w["window_id"] not in known and w.get("is_on_screen")
                         and w["bounds"]["width"] < 600 and w.get("title") != "OpenArc Engine Host"), None)
        return wait_until(found, 10, 0.3)

    def sheets(part: str, open_it, answer: str) -> None:
        """Capture each sheet opened by `open_it` and press its button labelled `answer`."""
        shots, opened = {}, {}
        for copy in copies:
            known = windows(copy)
            problem = open_it(copy)
            window = sheet(copy, known) if not problem else None
            if window is None:
                result[f"{copy.kind}_problem"] = problem or f"no sheet for {part}"
                continue
            pause(step.get("settle", 1.0))
            path = out / f"{name}-{part}.{copy.kind}.png"
            capture_settings(copy, window, path)
            shots[copy.kind], opened[copy.kind] = path, window
        for copy in copies:
            if copy.kind in opened and run([str(BIN / "ax"), "presslabel", str(copy.pid), answer],
                                           check=False).returncode:
                result[f"{copy.kind}_problem"] = f"no button {answer!r}"
            note_own_input()
            pause(0.8)
        result[part] = (compare(f"{name}-{part}", shots["gpui"], out) if len(shots) == len(copies)
                        else {"differs": 1.0})

    def from_menu(prefix: str, item: str, label: str = ""):
        def open_it(copy: Copy) -> str | None:
            # The topmost such row: the two interfaces list their rows in different orders.
            rows = sorted((e for e in copy.elements(prefix) if e["label"].startswith(label)), key=lambda e: e["frame"][1])
            frame = rows[0]["frame"] if rows else hover_frame({"hover": prefix, "label": label}, copies)
            menu = rows[0]["id"] if rows else prefix
            items = menu_items({"menu": menu, "label": label, "right_click": True, "choose": item}, copy, frame)
            return items if isinstance(items, str) else None
        return open_it

    # Each copy's links, read from its own pasteboard (`Copy.pasteboard`), never the person's clipboard.
    links: dict[str, list[str]] = {copy.kind: [] for copy in copies}
    try:
        for copy in copies:
            start(copy)
        opened = settings_step({"name": f"{name}-open", "settings": "Accounts", "settle": 2.0}, copies, out)
        result.update({key: value for key, value in opened.items() if key.endswith("_problem")})
        signed_out_first(copies, result, start, out, name)
        for copy in copies:
            mailed = len(server.codes())
            enter_email(copy)
            act({"focus": "browser.settings.account.email", "type": SYNC_EMAIL}, copy)
            press(copy, "browser.settings.account.send-code")
            codes = wait_until(lambda: (codes := server.codes()) and len(codes) > mailed and codes, 20, 0.5)
            if not codes:
                result[f"{copy.kind}_problem"] = "no sign-in code came"
                continue
            act({"focus": "browser.settings.account.code", "type": codes[-1]}, copy)
            press(copy, "browser.settings.account.sign-in-with-code")
            pause(2.0)
            # Sync pauses, so what one copy adds stays out of the other.
            press(copy, "browser.settings.account.sync")
        pause(1.0)
        # The fixture's folder is empty: Blue goes into a folder of its own, the first one, to share.
        for copy in copies:
            frame = hover_frame({"hover": "browser.sidebar.tab.", "label": "Blue"}, copies)
            problem = menu_items({"menu": "browser.sidebar.tab.", "label": "Blue", "right_click": True,
                                  "choose": "New Folder"}, copy, frame)
            if isinstance(problem, str):
                result[f"{copy.kind}_problem"] = problem
            pause(0.8)
            copy.keys(["escape"])
        pause(1.0)
        for kind, prefix, item, label in (("space", "browser.sidebar.space-header.", "Share Space…", ""),
                                          ("folder", "browser.sidebar.folder.", "Share Folder…", "")):
            for copy in copies:
                run([str(BIN / "pasteboard"), "clear", copy.pasteboard()], check=False)
            sheets(f"{kind}-confirm", from_menu(prefix, item, label), "Share and Copy Link")
            for copy in copies:
                copied = (wait_until(lambda: copy.pasteboard_text().strip(), 5, 0.3) or "")
                address = urllib.parse.urlsplit(copied)
                if (address.scheme not in ("http", "https") or not address.hostname
                        or not address.path.strip("/") or copied in links[copy.kind]):
                    result[f"{copy.kind}_problem"] = f"no new {kind} link copied"
                    continue
                links[copy.kind].append(copied)
                # GPUI offers Open Link on a transient note, with no second confirmation sheet.
                if not wait_until(lambda: any(e["label"] == "Open Link"
                                              for e in copy.elements("browser.page-note.action")), 3, 0.15):
                    result[f"{copy.kind}_problem"] = f"no Open Link action for {kind}"
                tag = f"{name}-{kind}-copied"
                path = copy.capture(out / f"{tag}.{copy.kind}.png")
                result[f"{kind}-copied"] = compare(tag, path, out)
        result["links"] = links
        # Accounts lists the links as it shows: through another pane and back, each copy reads the list again after
        # both shared (AppKit kept the list it read after its own share, before the GPUI copy's).
        settings_step({"name": f"{name}-general", "settings": "General", "settle": 0.5}, copies, out)
        result["share-links"] = settings_step({"name": f"{name}-links", "settings": "Accounts", "settle": 2.0},
                                              copies, out)

        def share_id(copy: Copy) -> str:
            """The id of the folder link the copy copied; the other copy's when it copied none."""
            own = links[copy.kind]
            other = next((links[kind] for kind in links if kind != copy.kind and links[kind]), [])
            found = own or other
            if not own and found:
                result[f"{copy.kind}_problem"] = "copied no link; adds the other copy's"
            return found[-1].rstrip("/").rsplit("/", 1)[-1] if found else ""

        def from_link(copy: Copy) -> str | None:
            # The page's navigation stops where the app takes the link, so the command may wait on it: the sheet is
            # what counts.
            command = agent_command(copy, "open", f"openarc://share/{share_id(copy)}")
            try:
                command.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                command.kill()
            return None

        if any(links.values()):
            sheets("add", from_link, "Add Folder")
        pause(step.get("settle", 1.5))
        for copy in copies:
            copy.place()
        settle_both(copies, out / f"{name}.settle")
        shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        settings_step({"name": f"{name}-close", "settings": "Accounts", "settle": 1.5}, copies, out)
        for copy in copies:
            if not sign_out(copy):
                result[f"{copy.kind}_problem"] = "did not sign out"
    finally:
        server.close()
        for copy in copies:
            copy.stop()
            copy.restore_profile()
        for copy in copies:
            copy.launch()
            copy.find_window()
        pause(6)
        for copy in copies:
            copy.place()
    return result


def agent_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    name = step["name"]
    result: dict = {"name": name}
    if step["agent"] == "consent":
        # Earlier steps (notably sync) also use the isolated copy's CLI. Ask only when the check is
        # ready to answer the question. The following requests use the approval granted here.
        for copy in copies:
            answer = copy.control("pref-flag browser.settings.agentAutoApprove 0")
            if answer != "ok":
                raise RuntimeError(f"could not turn off automatic approval in {copy.kind}: {answer}")
        commands = {copy.kind: agent_command(copy, "tabs") for copy in copies}
        alerts = {}
        for copy in copies:
            alert = wait_until(copy.popup, 15, 0.3)
            if not alert:
                result[f"{copy.kind}_problem"] = "no question"
                continue
            alerts[copy.kind] = alert
        pause(step.get("settle", 1.0))
        shots = {}
        for copy in copies:
            if copy.kind in alerts:
                path = out / f"{name}.{copy.kind}.png"
                run(["/usr/sbin/screencapture", "-x", "-o", f"-l{alerts[copy.kind]['window_id']}", str(path)])
                shots[copy.kind] = path
        for copy in copies:
            run([str(BIN / "ax"), "presslabel", str(copy.pid), "Allow"], check=False)
            note_own_input()
        for copy in copies:
            try:
                output, errors = commands[copy.kind].communicate(timeout=20)
            except subprocess.TimeoutExpired:
                commands[copy.kind].kill()
                output, errors = "", "no answer"
            result[f"{copy.kind}_answer"] = (output.strip().splitlines() or [errors.strip()])[0][:200]
            result[f"{copy.kind}_tabs"] = len(output.strip().splitlines())
        if len(shots) == len(copies):
            result.update(compare(name, shots["gpui"], out))
        else:
            result["differs"] = 1.0
        return result
    if step["agent"] in ("answers", "commands"):
        answers = {}
        for copy in copies:
            arguments = step.get("args", ["commands", "--json"])
            command = agent_command(copy, *arguments)
            try:
                output, errors = command.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                command.kill()
                output, errors = "", "no answer"
            try:
                answers[copy.kind] = json.loads(output)
            except ValueError:
                answers[copy.kind] = (output.strip() or errors.strip())[:300]
        if step["agent"] == "commands":
            # Every command both list, and those whose availability differs.
            listed = {kind: {entry["id"]: entry for entry in answer} if isinstance(answer, list) else {}
                      for kind, answer in answers.items()}
            gpui = listed["gpui"]
            stored = reference(name, "commands", gpui)
            result["missing"] = [id for id in stored if id not in gpui]
            result["titles_differ"] = [id for id in stored if id in gpui and stored[id]["title"] != gpui[id]["title"]]
            result["no_longer_available"] = [id for id in stored if stored[id]["available"]
                                             and not gpui.get(id, {}).get("available")]
            result["newly_available"] = [id for id in gpui if gpui[id]["available"]
                                         and not stored.get(id, {}).get("available")]
            # `show`: the availability of these commands, as the step's point.
            result["shown"] = {id: gpui.get(id, {}).get("available") for id in step.get("show", [])}
            result["differs"] = round(len(result["missing"]) / max(len(stored), 1), 4)
            return result
        if step.get("keep"):
            answers = {kind: {key: answer.get(key) for key in step["keep"]} if isinstance(answer, dict) else answer
                       for kind, answer in answers.items()}
        result["answers"] = answers
        result["differs"] = 0.0 if reference(name, "answers", answers["gpui"]) == plain(answers["gpui"]) else 1.0
        if not step.get("capture"):
            return result
        answers_differ = result["differs"]
        pause(step.get("settle", 1.0))
        shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
        result.update(compare(name, shots["gpui"], out))
        result["answers_differ"] = answers_differ
        return result
    if step["agent"] == "run":
        for copy in copies:
            if step.get("press_first"):
                copy.press(step["press_first"])
                pause(1.0)
            # The welcome's steps start the copies again: their browser windows are new.
            copy.window = copy.find_window()
            arguments = [Pages.url(argument[5:]) if argument.startswith("PAGE:")
                         else str(HERE / "pages" / argument[10:]) if argument.startswith("PAGE_FILE:") else argument
                         for argument in step["args"]]
            command = agent_command(copy, *arguments, session=step.get("session"))
            try:
                output, errors = command.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                command.kill()
                output, errors = "", "no answer"
            if command.returncode:
                result[f"{copy.kind}_problem"] = errors.strip()[:200]
            # What the command printed, for steps that read the page (`eval`).
            if step.get("keep_output"):
                result[f"{copy.kind}_output"] = output.strip()[:400]
    if step["agent"] == "presence":
        # An action in the tab the person looks at: a scroll changes nothing on the fixture's short pages.
        for copy in copies:
            command = agent_command(copy, "scroll", "1", "--no-changes")
            try:
                _, errors = command.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                command.kill()
                errors = "no answer"
            if command.returncode:
                result[f"{copy.kind}_problem"] = errors.strip()[:200]
    pause(step.get("settle", 1.0))
    if "agents_heading" in step:
        for copy in copies:
            state = json.loads(copy.control("state"))
            if state.get("agents_heading") != step["agents_heading"]:
                result[f"{copy.kind}_problem"] = f"expected Agents heading visible: {step['agents_heading']}"
    shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
    result.update(compare(name, shots["gpui"], out))
    return result


def journey_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """A regression journey: the shell presses its own controls and expects what the journey's file says. Only a
    failed one leaves a picture."""
    result: dict = {"name": step["name"], "differs": 0.0}
    for copy in copies:
        copy.control("pref-flag browser.settings.agentAutoApprove 1")
        journeys.layout_as_new(json.loads(copy.control("state")), copy.control)
        played = journeys.Copy(copy.agent_socket(), str(agent_cli(copy)))
        if problem := journeys.play(played, step["journey"], Pages.url("").rstrip("/")):
            result[f"{copy.kind}_problem"] = problem[:300]
            played.call("ui", "screenshot", str(out / f"{step['name']}.{copy.kind}.png"))
    return result


def plugin_step(step: dict, copies: tuple[Copy, ...], out: Path) -> dict:
    """The smoke test's plugin through each copy's own `openarc`: `consent` turns it on and captures the consent panel
    before pressing Allow, `run` runs a command and captures the window (a toast), `view` runs a command with a view
    and captures its panel, `theme` picks the plugin's theme and `disable` turns it off."""
    name = step["name"]
    result: dict = {"name": name}
    if step["plugin"] == "settings":
        result.update(settings_step({"name": f"{name}-pane", "settings": "General", "settle": 1.0}, copies, out))
        result["name"] = name

        def enabled(copy: Copy) -> bool | str | None:
            listed, _ = agent_command(copy, "plugins", "list", "--json").communicate(timeout=30)
            try:
                plugins = json.loads(listed).get("plugins", [])
                return next((plugin["enabled"] for plugin in plugins if plugin["name"] == "example"), None)
            except ValueError:
                return listed.strip()[:200]
        for copy in copies:
            states = []
            for _ in range(step.get("presses", 1)):
                if not copy.press("browser.settings.plugin:example"):
                    result[f"{copy.kind}_problem"] = "no switch browser.settings.plugin:example"
                note_own_input()
                pause(step.get("settle", 1.0))
                states.append(enabled(copy))
            result[f"{copy.kind}_enabled"] = states
        # Off after the first press, on after the second, in both.
        wanted = [index % 2 == 1 for index in range(step.get("presses", 1))]
        result["differs"] = 0.0 if all(result.get(f"{copy.kind}_enabled") == wanted for copy in copies) else 1.0
        return result
    arguments = {
        "consent": ["plugins", "enable", "example"],
        "run": ["plugins", "run", "example", *step.get("args", [])],
        "view": ["plugins", "run", "example", *step.get("args", [])],
        "theme": ["themes", "use", step.get("theme", "")],
        "disable": ["plugins", "disable", "example"],
    }[step["plugin"]]
    commands = {copy.kind: agent_command(copy, *arguments) for copy in copies}
    shots = {}
    if step["plugin"] in ("consent", "view"):
        panels = {}
        for copy in copies:
            panel = wait_until(copy.popup, 15, 0.3)
            if panel:
                panels[copy.kind] = panel
            else:
                result[f"{copy.kind}_problem"] = "no panel"
        pause(step.get("settle", 1.0))
        for copy in copies:
            if copy.kind in panels:
                path = out / f"{name}.{copy.kind}.png"
                run(["/usr/sbin/screencapture", "-x", "-o", f"-l{panels[copy.kind]['window_id']}", str(path)])
                shots[copy.kind] = path
                b = panels[copy.kind]["bounds"]
                window_x, window_y, window_width, window_height = copy.bounds()
                # A child window's capture can take in its parent too: keep the panel.
                image = Image.open(path)
                if image.width > b["width"] * 2 + 4:
                    left, top = min(b["x"], window_x), min(b["y"], window_y)
                    scale = image.width / (max(b["x"] + b["width"], window_x + window_width) - left)
                    image.crop(tuple(round(value * scale) for value in (
                        b["x"] - left, b["y"] - top, b["x"] - left + b["width"], b["y"] - top + b["height"]))).save(path)
                result[f"{copy.kind}_panel"] = [round(b["x"] - window_x), round(b["y"] - window_y),
                                                round(b["width"]), round(b["height"])]
        if step["plugin"] == "consent":
            for copy in copies:
                run([str(BIN / "ax"), "presslabel", str(copy.pid), "Turn On"], check=False)
                note_own_input()
    for copy in copies:
        try:
            output, errors = commands[copy.kind].communicate(timeout=30)
        except subprocess.TimeoutExpired:
            commands[copy.kind].kill()
            output, errors = "", "no answer"
        result[f"{copy.kind}_answer"] = (output.strip() or errors.strip())[:300]
    if step["plugin"] not in ("consent", "view"):
        pause(step.get("settle", 1.0))
        shots = {copy.kind: copy.capture(out / f"{name}.{copy.kind}.png") for copy in copies}
    if len(shots) == len(copies):
        result.update(compare(name, shots["gpui"], out))
    else:
        result["differs"] = 1.0
    return result


def stop_copies(*kinds: str) -> None:
    cleanup = [sys.executable, str(ROOT / "script/cleanup_test_webkit.py"), "--apply"]
    for kind in kinds:
        copy = Copy(kind)
        copy.stop()
        cleanup.extend(["--finished", copy.bundle_id])
    subprocess.run(cleanup, check=False, stdout=sys.stderr)


# How many lanes a full run plays in. More would leave less of the Mac to the person and other work.
LANES = 5
# Why a step was not played: the process that was to play it ended.
LANE_STOP = "its lane stopped before it"
# A run of a few steps plays in one lane.
SHORT_RUN = 40


def step_seconds() -> dict[str, float]:
    """How long each step took in the last run it played in."""
    try:
        return json.loads((WORK / "step-seconds.json").read_text())
    except (OSError, ValueError):
        return {}


class Lane:
    """One lane's process, on the display with its number."""

    def __init__(self, number: int, options: argparse.Namespace):
        self.number = number
        self.process = subprocess.Popen(
            [sys.executable, str(Path(__file__).resolve()), "lane", "--out", str(options.out), *[f"--{flag.replace('_', '-')}" for flag in
                                          ("pointer", "mac_free", "keep", "bundled_shell", "accept")
                                          if getattr(options, flag)]],
            env=dict(os.environ, OPENARC_PARITY_LANE=str(number), PYTHONUNBUFFERED="1"),
            stdin=subprocess.PIPE, text=True)

    def tell(self, line: str) -> None:
        try:
            self.process.stdin.write(line + "\n")
            self.process.stdin.flush()
        except (OSError, ValueError):
            pass

    def stop(self) -> None:
        """The end of its input stops a lane that still plays, and its copy with it."""
        try:
            self.process.stdin.close()
        except OSError:
            pass
        try:
            self.process.wait(timeout=60)
        except subprocess.TimeoutExpired:
            self.process.kill()

    def results(self, out: Path) -> list[dict]:
        """What it played; a step it never came to is a failed one."""
        path = out / "lanes" / str(self.number) / "results.json"
        played = json.loads(path.read_text()) if path.exists() else []
        names = {result["name"] for result in played}
        given = [name for chain in Chains(out).read() if chain["lane"] == self.number for name in chain["steps"]]
        for result in played:
            result["lane"] = self.number
        return played + [{"name": name, "differs": 1.0, "run_problem": LANE_STOP, "lane": self.number}
                         for name in given if name not in names]


def play_slid(results: list[dict], options: argparse.Namespace) -> list[dict]:
    """Plays the failed steps again that the screens slid under (`Beacon` in still.swift): a window that moves as it is
    filmed, or as its place is read, says nothing about the app. What the second time shows counts."""
    slid = [result["name"] for result in results if result.get("slides") and troubled(result)]
    if not slid:
        return results
    log(f"The screens slid as {', '.join(slid)} failed: playing them again")
    again = argparse.Namespace(**{**vars(options), "out": options.out / "slid", "accept": False})
    again.out.mkdir(parents=True)
    second = {result["name"]: result for result in play_lanes(
        scenes.select(SCENARIO, slid, [], options.pointer), again, few_apart=True)}
    for result in results:
        if result["name"] in slid:
            played = second[result["name"]]
            for key in [key for key in result if key.endswith("_problem")]:
                del result[key]
            result.update({key: value for key, value in played.items() if key.endswith("_problem") or key == "differs"})
            result["played_again"] = "the screens slid the first time; its pictures are in slid/"
    return results


def not_taken(chains: Chains, played: list[dict]) -> list[dict]:
    """The steps no lane took, as every one had stopped."""
    clipboard = any(result.get("skipped") == CLIPBOARD_STOP for result in played)
    why = {"skipped": CLIPBOARD_STOP} if clipboard else {"differs": 1.0, "run_problem": LANE_STOP}
    return [{"name": name, **why} for chain in chains.read() if not chain["lane"] for name in chain["steps"]]


def changed_clipboard(results: list[dict]) -> set[str]:
    """The steps during which the person's clipboard changed with nobody using the Mac."""
    return {result["name"] for result in results
            if "clipboard_changed" in result and "someone" not in result["clipboard_changed"]}


def settle_clipboard(results: list[dict], options: argparse.Namespace) -> list[dict]:
    """Plays the steps during which the person's clipboard changed again: one that changes it each time is at fault,
    and what the lanes had left when they stopped stays unplayed. Otherwise someone else copied, and the rest plays."""
    for turn in range(1, 4):
        suspects = changed_clipboard(results)
        if not suspects:
            break
        log(f"The person's clipboard changed during {', '.join(sorted(suspects))}: playing them again")
        again = argparse.Namespace(**{**vars(options), "out": options.out / f"clipboard-{turn}", "accept": False})
        again.out.mkdir(parents=True)
        guilty = suspects & changed_clipboard(
            play_lanes(scenes.select(SCENARIO, sorted(suspects), [], options.pointer), again, few_apart=True))
        for result in results:
            if result["name"] in guilty:
                result.update(clipboard_problem="the person's clipboard changed each time the step played", differs=1.0)
            elif result["name"] in suspects:
                result["clipboard_changed"] += "; someone else copied: it did not change when the step played again"
        rest = [result["name"] for result in results if result.get("skipped") == CLIPBOARD_STOP]
        if guilty or not rest:
            break
        log(f"No step changes the person's clipboard: playing the {len(rest)} steps left")
        shutil.rmtree(options.out / "lanes", ignore_errors=True)
        played = {result["name"]: result
                  for result in play_lanes(scenes.select(SCENARIO, rest, [], options.pointer), options)}
        results = [played.get(result["name"], result) for result in results]
    for result in results:
        if result.get("skipped") == CLIPBOARD_STOP:
            del result["skipped"]
            result.update(run_problem=CLIPBOARD_STOP, differs=1.0)
    return results


def play_lanes(steps: list[dict], options: argparse.Namespace, few_apart: bool = False) -> list[dict]:
    """Plays the steps in lanes side by side, each a process with a copy, a display and a profile of its own. A few
    play in one lane, unless they are to be `few_apart`."""
    (WORK / "clipboard-changes").unlink(missing_ok=True)
    alone = options.pointer or FRONT_ALLOWED or (len(steps) <= SHORT_RUN and not few_apart)
    split = scenes.by_length(scenes.chains(steps), step_seconds())
    chains = Chains(options.out)
    chains.write([steps] if alone else split)
    count = 1 if alone else min(options.lanes, len(split))
    # The app the lanes clone is brought up to date once.
    if options.bundled_shell:
        check_bundled_shell({"gpui": bundle_hashes(WORK / "OpenArcParityGPUI.app")})
    else:
        Copy("gpui").refresh_library()
    log(f"{len(steps)} steps in {count} lane{'s' if count > 1 else ''}")
    pages = Pages(serve=not any(step.get("share_frames") for step in steps))
    displays = Displays(count)
    lanes: list[Lane] = []
    try:
        for number in range(1, count + 1):
            lanes.append(Lane(number, options))
        displays.hand_out(lambda index, line: lanes[index].tell(line))
        for lane in lanes:
            lane.process.wait()
    finally:
        for lane in lanes:
            lane.stop()
        displays.close()
        pages.close()
    order = {step["name"]: index for index, step in enumerate(SCENARIO)}
    results = [result for lane in lanes for result in lane.results(options.out)]
    results = sorted(results + not_taken(chains, results), key=lambda result: order[result["name"]])
    seconds = step_seconds() | {result["name"]: result["seconds"] for result in results if "seconds" in result}
    (WORK / "step-seconds.json").write_text(json.dumps(seconds, indent=0, sort_keys=True))
    return results


def troubled(result: dict) -> bool:
    """A step with a problem of its own; a note about the screen alone is not one."""
    return any(key.endswith("_problem") and key != "screen_problem" and value for key, value in result.items())


def summary(results: list[dict], seconds: float) -> str:
    played = [result for result in results if "skipped" not in result]
    times = sorted(result["seconds"] for result in played if "seconds" in result)
    problems = [result["name"] for result in played if troubled(result)]
    differ = [result["name"] for result in played if not troubled(result) and result.get("differs", 0) >= 0.01]
    lines = [f"{len(played)} steps in {seconds / 60:.1f} min, median {statistics.median(times or [0]):.1f} s: "
             f"{len(problems)} with a problem, {len(differ)} that differ from the reference by 1% or more, "
             f"{len(results) - len(played)} skipped"]
    if problems:
        lines.append(f"With a problem: {', '.join(problems)}")
    # One item of a long menu is less than a percent of it.
    lists = [result["name"] for result in played
             if any(result.get(key) for key in ("menu_missing", "menu_extra", "ids_missing", "ids_new"))]
    if lists:
        lines.append(f"With items missing or new: {', '.join(lists)}")
    return "\n".join(lines)


def slowest(results: list[dict], count: int) -> str:
    """The steps that took longest, with the phases their time went to."""
    timed_steps = sorted((result for result in results if "seconds" in result), key=lambda r: -r["seconds"])
    total = sum(result["seconds"] for result in timed_steps)
    lines = [f"{len(timed_steps)} steps, {total / 60:.1f} min of steps in all"]
    phases: dict[str, float] = {}
    for result in timed_steps:
        for name, spent in result.get("phases", {}).items():
            phases[name] = phases.get(name, 0) + spent
    lines.append("  " + ", ".join(f"{name} {spent / 60:.1f} min" for name, spent in
                                  sorted(phases.items(), key=lambda item: -item[1])))
    for result in timed_steps[:count]:
        spent = ", ".join(f"{name} {value:.1f}" for name, value in
                          sorted(result.get("phases", {}).items(), key=lambda item: -item[1])[:4])
        lines.append(f"{result['seconds']:6.1f} s  {result['name']:32} {spent}")
    return "\n".join(lines)


def stop_lanes() -> None:
    """Stops the copies of every lane under the run's folder."""
    global LANE, LANE_TAG
    for lane in [0, *sorted(int(path.name) for path in (WORK / "lanes").glob("*") if path.name.isdigit())]:
        LANE, LANE_TAG = lane, f"-{lane}" if lane else ""
        stop_copies("gpui", "peer")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("action", choices=["prepare", "run", "slowest", "stop", "seed", "lane"],
                        help="`lane` is what `run` starts for each lane")
    parser.add_argument("names", nargs="*", help="prepare: the built OpenArc.app; run: steps to play")
    parser.add_argument("--out", type=Path, default=WORK / "report")
    parser.add_argument("--area", type=lambda value: value.split(","), default=[], metavar="AREA,...",
                        help=f"play these areas' steps: {', '.join(scenes.AREAS)}")
    parser.add_argument("--lanes", type=int, default=LANES,
                        help=f"copies playing side by side in a run of more than {SHORT_RUN} steps ({LANES})")
    parser.add_argument("--skip", type=lambda value: value.split(","), default=[], metavar="STEP,...",
                        help="leave these steps out, as one whose host is away; the report names them")
    parser.add_argument("--list", action="store_true", help="print the steps the run would play, and play nothing")
    parser.add_argument("--pointer", action="store_true", help="also run steps that move the real pointer or show menus: only while nobody uses the Mac")
    parser.add_argument("--mac-free", action="store_true",
                        help="with --pointer: the owner said nobody uses the Mac, so pointer steps skip the idle check")
    parser.add_argument("--keep", action="store_true", help="leave the copy running after the run")
    parser.add_argument("--bundled-shell", action="store_true",
                        help="prepare and run with the app's own shell, without a Debug rebuild")
    parser.add_argument("--accept", action="store_true",
                        help="keep this run's pictures and facts as the reference later runs are compared with")
    options = parser.parse_args()
    if options.action == "prepare":
        if not options.names:
            parser.error("prepare needs the built OpenArc.app")
        prepare(Path(options.names[0]).resolve(), options.bundled_shell)
    elif options.action == "seed":
        seed(Copy("gpui"))
    elif options.action == "stop":
        stop_lanes()
    elif options.action == "slowest":
        count = int(options.names[0]) if options.names else 25
        print(slowest(json.loads((options.out / "results.json").read_text()), count))
    elif options.action == "lane":
        import_home()
        ACCEPT[0] = options.accept
        try:
            play(Chains(options.out), options.out, options.pointer, options.mac_free, options.bundled_shell)
        finally:
            if not options.keep:
                stop_copies("gpui")
    else:
        steps = scenes.select(SCENARIO, options.names, options.area, options.pointer)
        left_out = [step for step in steps if step["name"] in options.skip]
        steps = [step for step in steps if step not in left_out]
        if options.list:
            print("\n".join(step["name"] for step in steps))
            return
        with own_display.only_run(log):
            started = time.monotonic()
            build_tools()
            shutil.rmtree(options.out, ignore_errors=True)
            options.out.mkdir(parents=True)
            results = play_lanes(steps, options)
            results = play_slid(settle_clipboard(results, options), options)
        results += [{"name": step["name"], "skipped": "left out of this run (--skip)"} for step in left_out]
        page = report(results, options.out)
        for result in results:
            print(f"{result['name']:22} " + outcome(result))
        log(f"Report: {page}")
        print(summary(results, time.monotonic() - started))
        if any(result.get("run_problem") == LANE_STOP for result in results):
            raise SystemExit(1)


if __name__ == "__main__":
    signal.signal(signal.SIGINT, signal.default_int_handler)
    sys.exit(main())
