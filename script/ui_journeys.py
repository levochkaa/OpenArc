#!/usr/bin/env python3
"""Plays the regression journeys written as `openarc ui run` files, in OpenArc's own interface.

    script/ui_journeys.py                                  # the Debug build, in a background copy of its own
    script/ui_journeys.py --app PATH/OpenArc.app           # another build
    script/ui_journeys.py --only tabs-close-button-closes-tab
    script/ui_journeys.py --windowless                     # seconds, without an app, a display or an engine
    script/ui_journeys.py --socket S --cli PATH/openarc    # a copy that already runs for checks, on any system

`script/regression/journeys/<journey id>.ui` plays that journey of `script/regression/journeys.json`. In a file
`{site}` is where the fixture pages are served and `{host}` the same without the scheme; a `coverage` line fails when
something in sight takes a click and has no role or name, and every file ends with one. A `relaunch` line quits
OpenArc and starts it again on the same data.

The first lines say what a journey needs. `as-person` lets it press what is kept for the person ([person only]: a
site's permission, a sign-in) and see private windows. `browsers` puts the made-up browsers of
`regression/browsers.py` where an import looks. `welcome` starts as for someone new, and `fresh` with nothing another
journey left (a second window, a changed setting, a tip already shown): both get a copy of their own. `in-memory`
needs what a copy in the background has not got (made-up answers, sound, macOS's own permissions, the keyboard's
focus, a page in full screen, a new window in front of the others) or has too much of (this Mac's browsers),
`updated` starts as after an update and `web-app` starts the installed app of the red page: these three play only with
--windowless. The scenario runs of `gpui_shell` leave out a file with any of them. `on macos-gpui windows` keeps a file
to those systems, and a line further down that starts `on windows linux:` is a command of those systems alone.

The clicks and keys are sent inside the app: no screen access, no pointer, nothing comes to the front, and
the copy's windows open on a virtual display of its own (own_display.py), never on the person's. With --pointer
(Mac, needs cua-driver) the clicks and drags come from the system instead, into the copy's window in the background,
through what the system puts between the pointer and a control: a page's window over it, a title bar that moves the
window. The keys and the hover stay the app's own, and so does a press right after a `hover`: a window behind others
shows no hover for the system's pointer, and what the hover uncovered would be gone.

--wander COUNT takes no file: each walk presses, drags and types into whatever shows, picked by its number, and fails
when the shell panics, hangs, leaves a control without a name or loses its place (ui_check/wander.rs). --seed plays one
again.

With --windowless the shell's own window plays them in memory over pages that only stand for the engine's
(Desktop/openarc-shell/src/ui_check.rs): for every edit of the shell. It builds what it needs, plays the journeys side
by side and draws the same picture every time (--pictures). It sees nothing of a real page, the engine or the system.

Exit status: 0 when every journey passed, 1 when one failed, 2 when the copy did not start. Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import plistlib
import random
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(ROOT / "script"), str(ROOT / "script/regression")]

import browsers  # noqa: E402

JOURNEYS = ROOT / "script/regression/journeys"
PAGES = ROOT / "script/gpui_shell/parity/pages"
DEBUG_APP = ROOT / ".build/xcode/Build/Products/Debug/OpenArc.app"
# Chromium takes every name under localhost to the loopback; localhost itself would show the developer toolbar.
HOST = "openarc-check.localhost"
# One journey takes seconds; past this the app hangs.
JOURNEY_LIMIT = 60
# What a file needs of the copy it is played in: its first lines.
NEEDS = re.compile(r"\A(?:\s*(?:as-person|welcome|browsers|fresh|in-memory|updated|web-app|on(?: (?:macos-gpui|windows|linux))+)\s*$\n?)+",
                   re.MULTILINE)
# `on windows linux: press Alt+Shift+=`: a command of those systems alone.
ONLY_ON = re.compile(r"^[ \t]*on((?: (?:macos-gpui|windows|linux))+): *(.*)$", re.MULTILINE)
RELAUNCH = re.compile(r"^\s*relaunch\s*$\n?", re.MULTILINE)
FLAGS = {"as-person": "--ui-press-protected", "welcome": "--show-onboarding"}
# What another file in the same copy would spoil.
OWN_COPY = {"fresh", "welcome"}
# What only --windowless can give a file.
IN_MEMORY = {"in-memory", "updated", "web-app"}
# How long a copy may take to write its session and preferences before it is quit.
SAVE_SECONDS = 3
# Sessions the calls must not be taken for: their own names would show in the copy.
AGENT_VARIABLES = ("CLAUDE_CODE_SESSION_ID", "T3CODE_THREAD_ID", "CODEX_THREAD_ID")


class Copy:
    """A running OpenArc, reached through its command line tool."""

    def __init__(self, socket: str, cli: str):
        self.cli = cli
        self.env = {key: value for key, value in os.environ.items() if key not in AGENT_VARIABLES}
        self.env["OPENARC_AGENT_SOCKET"] = socket

    def call(self, *arguments: str, stdin: str | None = None) -> subprocess.CompletedProcess:
        return subprocess.run([self.cli, *arguments], input=stdin, capture_output=True, text=True,
                              encoding="utf-8", timeout=JOURNEY_LIMIT, env=self.env)

    def json(self, *arguments: str, stdin: str | None = None):
        done = self.call("--json", *arguments, stdin=stdin)
        try:
            return json.loads(done.stdout)
        except ValueError:
            raise RuntimeError((done.stderr or done.stdout).strip() or "no answer") from None

    def clear(self) -> None:
        """Back to one browser window with an empty sidebar: no tabs along the top, Library, bookmarks bar, notice, menus or
        Settings."""
        for _ in range(4):
            windows = self.json("ui", "windows")["windows"]
            snapshot = self.call("ui", "snapshot", "--ids").stdout
            if "browser.settings.pane." in snapshot:
                self.call("ui", "press", "Mod+W")
            elif len(windows) > 1 or "browser.command." in snapshot:
                self.call("ui", "press", "Escape")
            else:
                break
        if "browser.top-tabs" in snapshot:
            self.call("settings", "set", "tabs-position", "sidebar")
            self.call("settings", "set", "top-tabs-width", "shrink")
        if "browser.library.back" in snapshot:
            self.call("ui", "click", "browser.library.back")
        if "browser.bookmarks." in snapshot:
            self.call("ui", "press", "Mod+Shift+B")
        for tab in self.json("tabs") or []:
            # A pinned one closed keeps its row.
            if tab.get("pinned"):
                self.call("pin", tab["id"])
            self.call("close", tab["id"])
        self.call("ui", "wait", "browser.page-note", "--gone", "--ms", "8000")


def this_system() -> str:
    """This system, as the plan names it."""
    return {"darwin": "macos-gpui", "win32": "windows"}.get(sys.platform, "linux")


def commands(path: Path, site: str, system: str | None = None) -> str:
    system = system or this_system()
    text = NEEDS.sub("", path.read_text(encoding="utf-8"))
    # Another system's line stays as a comment: a failure counts the lines.
    text = ONLY_ON.sub(lambda line: line[2] if system in line[1].split() else f"# {line[2]}", text)
    return text.replace("{site}", site).replace("{host}", site.partition("://")[2]) + "\ncoverage\n"


def launches(lines: str) -> list[str]:
    """The commands of each start of OpenArc."""
    return RELAUNCH.split(lines)


def first_lines(path: Path) -> list[str]:
    first = NEEDS.match(path.read_text(encoding="utf-8"))
    return first[0].split("\n") if first else []


def needs(path: Path) -> frozenset[str]:
    return frozenset(line.strip() for line in first_lines(path) if line.strip() and not line.startswith("on "))


def systems(path: Path) -> list[str]:
    """The systems whose keys and controls a file presses; empty for all the plan names."""
    return [system for line in first_lines(path) if line.startswith("on ") for system in line.split()[1:]]


def shares_a_copy(path: Path) -> bool:
    """Whether a file can be played in a copy that others use before and after it."""
    return not needs(path) and not RELAUNCH.search(path.read_text(encoding="utf-8"))


def planned() -> dict[str, list[str]]:
    """Each journey's systems in the plan."""
    plan = json.loads((ROOT / "script/regression/journeys.json").read_text(encoding="utf-8"))["journeys"]
    return {journey["id"]: journey["platforms"] for journey in plan}


def plays_here(path: Path, platforms: dict[str, list[str]], system: str | None = None) -> bool:
    """Whether the plan has the journey on this system and its file is for it."""
    system = system or this_system()
    return system in platforms.get(path.stem, [system]) and system in (systems(path) or [system])


class WindowMoved(RuntimeError):
    """The window was not where the app had just said, or not as cua-driver last read it: worth another look."""


class BackgroundPointer:
    """The system's clicks and drags in a copy's windows on the Mac, which stay where they are behind the others."""

    def __init__(self, pid: int):
        from smoke_test import Cua

        self.pid = pid
        self.cua = Cua(session=f"oa-journeys-{pid}")
        # The screenshots' pixels a point, by window: cua-driver makes a large one smaller, and wants to
        # have read a window before it clicks in it.
        self.scales: dict[int, float] = {}

    def _at(self, place: dict) -> dict:
        """A place's window as cua-driver names it, and the point in its screenshot's pixels."""
        def off(window: dict) -> float:
            bounds = window["bounds"]
            return sum(abs(bounds[key] - place[name]) for key, name in
                       (("x", "left"), ("y", "top"), ("width", "width"), ("height", "height")))

        # The engine keeps a window of its own behind the browser's, in the same place.
        windows = [window for window in self.cua.windows(self.pid) if window.get("title") != "OpenArc Engine Host"]
        window = min(windows, key=off, default=None)
        if window is None or off(window) > 4:
            raise WindowMoved(f"no window of the copy is where \"{place['window']}\" says it is")
        bounds = window["bounds"]
        number = window["window_id"]
        if number not in self.scales:
            with tempfile.NamedTemporaryFile(suffix=".png") as picture:
                shot = self.cua.call("get_window_state", {
                    "pid": self.pid, "window_id": number, "include_accessibility_tree": False,
                    "screenshot_out_file": picture.name})
            self.scales[number] = shot.get("screenshot_width", bounds["width"]) / bounds["width"]
        scale = self.scales[number]
        return {"pid": self.pid, "window_id": number, "x": place["x"] * scale, "y": place["y"] * scale}

    def click(self, place: dict, button: str = "left", count: int = 1) -> None:
        self._send({("left", 1): "click", ("left", 2): "double_click", ("right", 1): "right_click"}[button, count],
                   self._at(place))

    def drag(self, start: dict, end: dict) -> None:
        at, to = self._at(start), self._at(end)
        if at["window_id"] != to["window_id"]:
            raise RuntimeError("a drag stays in one window")
        self._send("drag", {"pid": self.pid, "window_id": at["window_id"], "from_x": at["x"], "from_y": at["y"],
                            "to_x": to["x"], "to_y": to["y"]})

    def _send(self, tool: str, arguments: dict) -> None:
        try:
            self.cua.call(tool, arguments)
        except RuntimeError as error:
            if any(code in str(error) for code in ("screenshot_context_missing", "px_frame_mismatch")):
                # Its reading of the window is stale, and nothing was sent.
                self.scales.pop(arguments["window_id"], None)
                raise WindowMoved(str(error)) from None
            raise


PRESSES = {"click": ("left", 1), "dblclick": ("left", 2), "rclick": ("right", 1)}


def pointer_step(copy: Copy, pointer, line: str) -> bool:
    """Plays a line that presses or drags with `pointer`; False when the line does neither."""
    command, *words = shlex.split(line)
    if "sidebar" in words or any(word in ("--hold", "--with", "--at") for word in words):
        return False
    where = lambda *target: copy.json("ui", "click", *target, "--where")  # noqa: E731
    if command in PRESSES:
        act = lambda: pointer.click(where(*words), *PRESSES[command])  # noqa: E731
    elif command == "drag":
        offset = re.fullmatch(r"(-?[\d.]+),(-?[\d.]+)", words[-1])
        split = -1 if offset or len(words) == 2 else 2

        def act() -> None:
            start = where(*words[:split])
            end = ({**start, "x": start["x"] + float(offset[1]), "y": start["y"] + float(offset[2])} if offset
                   else where(*words[split:]))
            pointer.drag(start, end)
    else:
        return False
    for attempt in range(5):
        try:
            act()
            break
        except WindowMoved:
            # Such as Settings, which takes each pane's height in motion.
            if attempt == 4:
                raise
            time.sleep(0.2)
    copy.call("ui", "wait", "--settled")
    return True


def play_with_pointer(copy: Copy, path: Path, site: str, pointer, again=None, system: str | None = None) -> str | None:
    """As `play`, its presses and drags the system's: `pointer.click(place, button, count)` and
    `pointer.drag(start, end)`, a place being what `ui click --where` answers."""
    hovers = False
    for line in map(str.strip, commands(path, site, system).splitlines()):
        if not line or line.startswith("#"):
            continue
        if line == "relaunch":
            pointer = again()
            continue
        try:
            inside = hovers or not pointer_step(copy, pointer, line)
            if inside and (problem := problem_of(copy, line)):
                return problem
        except RuntimeError as error:
            return f"{line}: {error}"
        hovers = line.startswith("hover ")
    return None


def play(copy: Copy, path: Path, site: str, again=None, system: str | None = None) -> str | None:
    """Plays one file; what went wrong, or None. `again` quits the copy and starts it on the same data; `system` is the
    copy's when it runs on another machine."""
    first, *others = launches(commands(path, site, system))
    problem = problem_of(copy, first)
    for part in others:
        if problem:
            break
        again()
        problem = problem_of(copy, part)
    return problem


def problem_of(copy: Copy, lines: str) -> str | None:
    steps = copy.json("ui", "run", "-", stdin=lines + "\n")
    if not isinstance(steps, list):
        return f"no steps: {steps}"
    for number, step in enumerate(steps, 1):
        line = f"step {number}, {step.get('line') or step.get('method')}"
        if "error" in step:
            return f"{line}: {step['error']}"
        result = step.get("result")
        if isinstance(result, dict) and result.get("unnamed"):
            return f"{line}: no role or name: {'; '.join(result.get('list', []))}"
    return None


def start_copy(app: Path, out: Path, wanted: frozenset[str], site: str):
    """A background copy with its own bundle id, data and socket, as the smoke test starts one."""
    import smoke_test

    smoke_test.COPY_DIR = out / "copy"
    smoke_test.COPY_BUNDLE_ID = "com.levochkaa.OpenArc.journeys"
    smoke_test.COPY_NAME = "OpenArc Journeys"
    instance = smoke_test.Instance(app, out, smoke_test.find_identity(),
                                   ROOT / "script/smoke_test/fixtures/extension", "chrome")
    instance.more_arguments = [FLAGS[need] for need in sorted(wanted) if need in FLAGS]
    others = out / "browsers"
    shutil.rmtree(others, ignore_errors=True)
    if "browsers" in wanted:
        browsers.write(others, site)
    # Never the person's browsers, also when the journey needs none.
    instance.more_environment = {"OPENARC_IMPORT_HOME": str(others)}
    # A file of the same name would come down as "archive (1).zip".
    shutil.rmtree(out / "downloads", ignore_errors=True)
    instance.prepare({})
    # The files name controls by their English titles.
    instance._write_default("AppleLanguages", "-array", "en")
    # This build as the last one run: the card about an update would take room in the sidebar, then give it back.
    version = plistlib.loads((app / "Contents/Info.plist").read_bytes())["CFBundleShortVersionString"]
    instance._write_default("browser.whatsNew.lastRunVersion", "-string", f"{version} (999999)")
    instance.launch()
    instance.wait_ready()
    return instance


def windowless_environment(home: str) -> dict[str, str]:
    """What the check gets: a home of its own, English, and nothing of the person's."""
    kept = ("PATH", "SYSTEMROOT", "RUST_LOG", "RUST_BACKTRACE")
    env = {name: os.environ[name] for name in kept if name in os.environ}
    env |= {"HOME": home, "CFFIXED_USER_HOME": home, "TMPDIR": home, "TEMP": home, "TMP": home,
            # Where Windows programs look for the person's folders.
            "USERPROFILE": home, "APPDATA": home, "LOCALAPPDATA": home,
            "OPENARC_DATA_DIR": str(Path(home) / "data"), "LANGUAGE": "en", "LC_ALL": "en_US.UTF-8",
            # Never the person's browsers: without it an import asks their keychain.
            "OPENARC_IMPORT_HOME": str(Path(home) / "browsers")}
    return env


def play_windowless(path: Path, program: Path, out: Path, pictures: bool) -> tuple[str | None, float]:
    """Plays one file in a process and a home of its own: what went wrong, or None, and the seconds it took."""
    began = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="openarc-ui-check-") as home:
        failure = out / f"{path.stem}.png"
        failure.unlink(missing_ok=True)
        command = [str(program), "--pages", str(PAGES), "--failure", str(failure)]
        if pictures:
            (out / path.stem).mkdir(parents=True, exist_ok=True)
            command += ["--pictures", str(out / path.stem)]
        wanted = needs(path)
        command += [FLAGS["as-person"]] if "as-person" in wanted else []
        # The files name controls by their English titles.
        if sys.platform == "darwin":
            command += ["-AppleLanguages", "(en)"]
        env = windowless_environment(home)
        if "browsers" in wanted:
            browsers.write(Path(env["OPENARC_IMPORT_HOME"]), f"http://{HOST}:8000")
        steps = 0
        for part in launches(commands(path, f"http://{HOST}:8000")):
            script = Path(home) / path.name
            script.write_text(part, encoding="utf-8")
            again = ["--again", str(steps)] if steps else [FLAGS["welcome"]] if "welcome" in wanted else []
            again += ["--updated-from", "0.1.0"] if "updated" in wanted and not steps else []
            again += ["--web-app", f"http://{HOST}:8000/red.html"] if "web-app" in wanted else []
            try:
                done = subprocess.run([*command, *again, str(script)], capture_output=True, text=True,
                                      encoding="utf-8", timeout=JOURNEY_LIMIT, env=env, cwd=home)
            except subprocess.TimeoutExpired:
                return f"no end in {JOURNEY_LIMIT} s", time.monotonic() - began
            if done.returncode:
                break
            steps += int(done.stdout.partition(" ")[0] or 0)
    problem = None
    if done.returncode:
        problem = done.stdout.strip() or done.stderr.strip()[-2000:] or f"exit status {done.returncode}"
        if failure.exists():
            problem += f"\n     {failure}"
    return problem, time.monotonic() - began


def walk_start(seed: int) -> Path | None:
    """The journey whose end the walk of this number starts from."""
    platforms = planned()
    files = [path for path in sorted(JOURNEYS.glob("*.ui"))
             if plays_here(path, platforms) and not needs(path) & {"welcome", "updated", "web-app"}]
    # A step of a prime number of files: walks beside each other start far apart, and all files take their turn.
    return files[seed * 37 % len(files)] if seed % 10 else None


def walk_windowless(seed: int, steps: int, program: Path, out: Path, keep: bool) -> tuple[str | None, float]:
    """One walk from `seed` through whatever shows, in a process and a home of its own: what went wrong, or None."""
    began = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="openarc-ui-walk-") as home:
        failure = out / f"walk-{seed}.png"
        for old in (failure, failure.with_suffix(".txt"), failure.with_suffix(".log")):
            old.unlink(missing_ok=True)
        env = windowless_environment(home) | {"RUST_BACKTRACE": "1"}
        browsers.write(Path(env["OPENARC_IMPORT_HOME"]), f"http://{HOST}:8000")
        command = [str(program), "--pages", str(PAGES), "--failure", str(failure), "--wander", str(seed),
                   "--steps", str(steps)]
        # Each walk leaves from where another journey ends; every tenth from an empty window.
        if start := walk_start(seed):
            script = Path(home) / start.name
            script.write_text(launches(commands(start, f"http://{HOST}:8000"))[0], encoding="utf-8")
            command += [*([FLAGS["as-person"]] if "as-person" in needs(start) else []), str(script)]
        # Its steps are long: they go to a file, which stays when the walk fails.
        with failure.with_suffix(".log").open("w", encoding="utf-8") as log:
            try:
                done = subprocess.run(command, stdout=subprocess.PIPE, stderr=log, text=True, encoding="utf-8",
                                      timeout=max(JOURNEY_LIMIT, steps), env=env, cwd=home)
            except subprocess.TimeoutExpired:
                return f"no end; its steps: {failure.with_suffix('.log')}", time.monotonic() - began
    problem = None
    if done.returncode:
        text = failure.with_suffix(".log").read_text(encoding="utf-8", errors="replace")
        panic = re.search(r"panicked at .*(?:\n.*)?", text)
        problem = (panic[0].replace("\n", " ") if panic else done.stdout.strip()) or f"exit status {done.returncode}"
        start = walk_start(seed)
        problem += f"\n     after {start.stem if start else 'an empty window'}: {failure.with_suffix('.log')}"
    elif not keep:
        failure.with_suffix(".log").unlink()
    return problem, time.monotonic() - began


def run_walks(count: int, first: int, fresh: int, steps: int, out: Path, program: Path | None, keep: bool) -> int:
    """`count` walks from number `first` on and `fresh` more of numbers picked now, side by side."""
    if program is None and (program := build_windowless()) is None:
        return 2
    began = time.monotonic()
    failed = 0
    # Beside each other, so that each leaves from another journey.
    new = random.randrange(10_000, 1_000_000_000)
    seeds = [*range(first, first + count), *range(new, new + fresh)]
    if fresh:
        print(f"new walks: {new} to {new + fresh - 1}", flush=True)
    with ThreadPoolExecutor(max(2, (os.cpu_count() or 2) * 2 // 3)) as pool:
        for seed, (problem, seconds) in zip(seeds, pool.map(
                lambda seed: walk_windowless(seed, steps, program, out, keep), seeds)):
            if problem:
                failed += 1
                print(f"FAIL walk-{seed}  {seconds:.1f} s\n     {problem}", flush=True)
    print(f"{len(seeds) - failed} of {len(seeds)} walks passed in {time.monotonic() - began:.1f} s, {steps} steps each")
    return 1 if failed else 0


def build_windowless() -> Path | None:
    built = subprocess.run([str(ROOT / "script/gpui_shell.sh"), "ui-check"], stdout=subprocess.PIPE, text=True)
    return None if built.returncode else Path(built.stdout.strip().splitlines()[-1])


def run_windowless(files: list[Path], out: Path, pictures: bool, program: Path | None = None) -> int:
    if program is None and (program := build_windowless()) is None:
        return 2
    began = time.monotonic()
    failed = 0
    # Half the cores: the person works on the others.
    with ThreadPoolExecutor(max(2, (os.cpu_count() or 2) // 2)) as pool:
        played = pool.map(lambda path: play_windowless(path, program, out, pictures), files)
        for path, (problem, seconds) in zip(files, played):
            print(f"{'FAIL' if problem else 'ok  '} {path.stem}  {seconds:.1f} s", flush=True)
            if problem:
                failed += 1
                print(f"     {problem}", flush=True)
    print(f"{len(files) - failed} of {len(files)} journeys passed in {time.monotonic() - began:.1f} s")
    return 1 if failed else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--app", type=Path, default=DEBUG_APP, help="the OpenArc.app to copy (Mac)")
    parser.add_argument("--socket", help="the agent socket of a copy that already runs for checks")
    parser.add_argument("--cli", help="its command line tool, with --socket")
    parser.add_argument("--only", action="append", metavar="JOURNEY", help="play only this journey; repeat for more")
    parser.add_argument("--pointer", action="store_true", help="click and drag with the system's events (Mac)")
    parser.add_argument("--windowless", action="store_true", help="play in memory, without an app or an engine")
    parser.add_argument("--wander", type=int, metavar="COUNT",
                        help="with --windowless on Linux: COUNT random walks through the interface instead")
    parser.add_argument("--keep-steps", action="store_true", help="keep the steps of the walks that passed too")
    parser.add_argument("--seed", type=int, default=1, help="the first walk's number")
    parser.add_argument("--fresh", type=int, default=0, metavar="COUNT",
                        help="with --wander: COUNT more walks, of numbers picked now")
    parser.add_argument("--steps", type=int, default=200, help="the steps of a walk")
    parser.add_argument("--program", type=Path, help="the built check to play with, with --windowless")
    parser.add_argument("--pictures", action="store_true", help="keep a picture of every step, with --windowless")
    parser.add_argument("--out", type=Path, help="where logs and pictures of failures go")
    parser.add_argument("--keep", action="store_true", help="leave the copy running")
    options = parser.parse_args()
    if bool(options.socket) != bool(options.cli):
        parser.error("--socket and --cli go together")
    if options.pointer and options.socket:
        parser.error("--pointer needs a copy of its own")

    if options.windowless and (options.pointer or options.socket):
        parser.error("--windowless plays without a copy")
    if (options.pictures or options.program) and not options.windowless:
        parser.error("--pictures and --program go with --windowless")

    if options.wander and not (options.windowless and sys.platform == "linux"):
        # A random press may open the system's settings, a folder or another app.
        parser.error("--wander goes with --windowless, on Linux: script/quick_tests.py walks runs it there")

    files = sorted(JOURNEYS.glob("*.ui"))
    if options.only:
        unknown = set(options.only) - {path.stem for path in files}
        if unknown:
            parser.error(f"no such journey file: {', '.join(sorted(unknown))}")
        files = [path for path in files if path.stem in options.only]
    platforms = planned()
    files = [path for path in files if plays_here(path, platforms)]

    out = (options.out or Path(tempfile.mkdtemp(prefix="openarc-journeys-"))).resolve()
    out.mkdir(parents=True, exist_ok=True)
    if options.wander:
        return run_walks(options.wander, options.seed, options.fresh, options.steps, out,
                         options.program and options.program.resolve(), options.keep_steps)
    if options.windowless:
        return run_windowless(files, out, options.pictures, options.program and options.program.resolve())
    from smoke_test import FixtureServer

    server = FixtureServer(PAGES)
    site = f"http://{HOST}:{server.port}"
    instance = None

    pointer = None

    def fresh(wanted: frozenset[str] = frozenset()) -> Copy:
        nonlocal instance, pointer
        if options.socket:
            return Copy(options.socket, options.cli)
        if instance:
            instance.stop()
            instance.clean()
        instance = start_copy(options.app.resolve(), out, wanted, site)
        pointer = BackgroundPointer(instance.pid) if options.pointer else None
        return Copy(instance.socket, str(instance.cli_path))

    def again():
        """Quits the copy and starts it on the same data; the pointer for it."""
        nonlocal pointer
        time.sleep(SAVE_SECONDS)
        instance.stop()
        if FLAGS["welcome"] in instance.more_arguments:
            instance.more_arguments.remove(FLAGS["welcome"])
        instance.launch()
        instance.wait_ready()
        pointer = BackgroundPointer(instance.pid) if options.pointer else None
        return pointer

    if options.socket:
        # Nobody here may start that copy again.
        files = [path for path in files if shares_a_copy(path)]
    # Only the windowless check has the stand-in assistant.
    files = [path for path in files if not needs(path) & IN_MEMORY]
    # Those that need a copy of their own come last, the same needs together.
    files.sort(key=lambda path: sorted(needs(path)))
    failures = []
    started = time.monotonic()
    try:
        try:
            copy = fresh(needs(files[0]) if files else frozenset())
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            print(f"The copy did not start: {error}", file=sys.stderr)
            return 2
        for index, path in enumerate(files):
            began = time.monotonic()
            try:
                wanted = needs(path)
                # The welcome comes once.
                if index and (wanted != needs(files[index - 1]) or wanted & OWN_COPY):
                    copy = fresh(wanted)
                if not wanted & OWN_COPY:
                    copy.clear()
                if options.pointer:
                    problem = play_with_pointer(copy, path, site, pointer, again)
                else:
                    problem = play(copy, path, site, again)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                problem = str(error)
            alone = ""
            if problem and index and not wanted & OWN_COPY and not (options.socket or options.pointer):
                # An earlier journey's folder, Space or setting may be in its way: on its own it counts.
                try:
                    copy = fresh(wanted)
                    problem, alone = play(copy, path, site, again), "  in a new copy, not in the shared one"
                except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                    problem = str(error)
            print(f"{'FAIL' if problem else 'ok  '} {path.stem}  {time.monotonic() - began:.1f} s{alone}", flush=True)
            if problem:
                failures.append(path.stem)
                print(f"     {problem}", flush=True)
                picture = out / f"{path.stem}.png"
                try:
                    copy.call("ui", "screenshot", str(picture))
                    print(f"     {picture}", flush=True)
                    # What a failed journey left behind must not fail the next.
                    if index + 1 < len(files):
                        copy = fresh(wanted)
                except (RuntimeError, OSError, subprocess.SubprocessError) as error:
                    print(f"The copy did not start again: {error}", file=sys.stderr)
                    return 2
    finally:
        server.close()
        if instance and not options.keep:
            instance.stop()
            instance.clean()
    print(f"{len(files) - len(failures)} of {len(files)} journeys passed in {time.monotonic() - started:.0f} s")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
