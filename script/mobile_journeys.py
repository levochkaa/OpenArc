#!/usr/bin/env python3
"""Plays the regression journeys of the iOS and Android apps in simulators of this checkout's own.

    script/mobile_journeys.py                      # the Debug builds, iOS and Android at once
    script/mobile_journeys.py --build ios          # one of them, built first
    script/mobile_journeys.py --only ios-settings-opens-pushes-and-closes
    script/mobile_journeys.py --device "iPad Pro 11-inch (M5)" ios      # and --os 26.5; --device tablet android

`script/regression/journeys/mobile/<journey id>.ui` plays that journey of `script/regression/journeys.json` with the
commands of `script/mobile_ui.sh` (docs/mobile-ui-checks.md), one a line. In a file `{site}` is where the fixture pages
are served, `{host}` the same without the scheme, `{port}` its port and `{run}` a word of this play alone. A line that
starts with `ios:`, `android:`, `phone:` or `tablet:` is for that app or size alone, and a first line `welcome` starts
the app as for someone new. Each journey starts on a fresh app and ends with `coverage`, which fails when something in
sight takes a tap and has no name.

Exit status: 0 when every journey passed, 1 when one failed, 2 when an app did not start. Standard library only.
"""

from __future__ import annotations

import argparse
import json
import queue
import subprocess
import sys
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from http.server import ThreadingHTTPServer
from pathlib import Path
from typing import ClassVar

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "script"))
import build_slot  # noqa: E402
from smoke_test import QuietHandler  # noqa: E402

JOURNEYS = ROOT / "script/regression/journeys/mobile"
PAGES = ROOT / "script/gpui_shell/parity/pages"
TOOL = ROOT / "script/mobile_ui.sh"
PLATFORMS = ("ios", "android")
# A journey takes seconds; past this the app hangs.
JOURNEY_LIMIT = 120
# A simulator's first start, and its wait for another one to shut down (script/build_slot.py).
LAUNCH_LIMIT = 300 + build_slot.SIM_WAIT


def serve() -> ThreadingHTTPServer:
    """Serves the pages on a port of its own until `shutdown`."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Pages, directory=str(PAGES)))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


class NotStarted(RuntimeError):
    """The app does not run, so no journey can."""


def shows_welcome(path: Path) -> bool:
    """Whether the first line is the marker `welcome`: the app starts as for someone new."""
    return path.read_text(encoding="utf-8").startswith("welcome\n")


def commands(path: Path, site: str) -> str:
    text = path.read_text(encoding="utf-8").removeprefix("welcome\n")
    values = {"{site}": site, "{host}": site.partition("://")[2], "{port}": site.rpartition(":")[2],
              "{run}": uuid.uuid4().hex}
    for name, value in values.items():
        text = text.replace(name, value)
    return text + "\ncoverage\n"


class Pages(QuietHandler):
    """The fixture pages, and what a phone's journeys need of a server besides:

    - `/down/<word>/red.html` breaks the connection off until someone has opened `/up/<word>/…`.
    - `/scriptless/red.html` is the page under a policy that runs no scripts in it, as sites serve a picture by itself.
    - `/v1/auth/…` answers as a sync server that offers every way to sign in and takes no code.
    """

    up: ClassVar[set[str]] = set()
    is_scriptless = False

    def do_GET(self) -> None:
        self.is_scriptless = self.path.startswith("/scriptless/")
        self.path = self.path.removeprefix("/scriptless")
        if self.path == "/v1/auth/providers":
            return self.answer(200, {"providers": ["apple", "google", "github", "email"]})
        way, _, rest = self.path[1:].partition("/")
        if way in ("up", "down"):
            word, _, page = rest.partition("/")
            if way == "up":
                self.up.add(word)
            elif word not in self.up:
                self.close_connection = True
                return None
            self.path = f"/{page}"
        return super().do_GET()

    def do_POST(self) -> None:
        if not self.path.startswith("/v1/auth/"):
            return super().do_POST()
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path == "/v1/auth/email/start":
            return self.answer(202, {"expiresIn": 600, "resendIn": 30})
        return self.answer(401, {"error": "invalid_code"})

    def end_headers(self) -> None:
        if self.is_scriptless:
            self.send_header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; sandbox")
        super().end_headers()

    def answer(self, status: int, value: dict) -> None:
        body = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def problem_of(steps) -> str | None:
    """What went wrong in the answers of `run`, or None."""
    if not isinstance(steps, list):
        return f"no steps: {steps}"
    for number, step in enumerate(steps, 1):
        line = f"step {number}, {step.get('line') or step.get('method')}"
        if "error" in step:
            return f"{line}: {step['error']}"
        result = step.get("result")
        if isinstance(result, dict) and result.get("unnamed"):
            return f"{line}: no name: {'; '.join(result.get('list', []))}"
    return None


class Results:
    def __init__(self, platforms: list[str]):
        self.failed: dict[str, list[str]] = {platform: [] for platform in platforms}
        self.not_started: dict[str, str] = {}
        # Set once the first app of the platform runs, or never will.
        self.first_runs = {platform: threading.Event() for platform in platforms}


class Lane:
    """One running app, reached through `script/mobile_ui.sh`. Several of a platform share its journeys."""

    def __init__(self, platform: str, number: int, options: argparse.Namespace, out: Path):
        self.platform = platform
        self.number = number
        self.name = f"journeys-{platform}-{number}"
        self.options = options
        self.out = out

    def call(self, *arguments: str, stdin: str | None = None):
        return subprocess.run([TOOL, "--on", self.name, *arguments], input=stdin, capture_output=True, text=True,
                              timeout=JOURNEY_LIMIT)

    def launch(self, welcome: bool) -> None:
        words = ["launch", self.platform, "--as", self.name, "--fresh"]
        if welcome:
            words.append("--onboarding")
        if self.options.device:
            words += ["--device", self.options.device]
        if self.options.os and self.platform == "ios":
            words += ["--os", self.options.os]
        if self.platform == "ios":
            # The account's own server, which Android's debug app lets choose by itself.
            words += ["--", "--show-sync-server"]
        # Its standard error is shown as it comes: a simulator that waits for another one says so there.
        done = subprocess.run([TOOL, *words], stdout=subprocess.PIPE, text=True, timeout=LAUNCH_LIMIT)
        if done.returncode:
            raise NotStarted(done.stdout.strip()[-2000:] or f"{self.name}, see above")

    def play(self, path: Path, site: str) -> str | None:
        done = self.call("run", "-", "--json", stdin=commands(path, site))
        try:
            return problem_of(json.loads(done.stdout))
        except ValueError:
            return (done.stderr or done.stdout).strip() or "no answer"

    def play_all(self, files: queue.SimpleQueue, site: str, results: Results) -> None:
        """Plays what is left of `files`, one after another, each on a fresh app. Only the first simulator is worth
        waiting for: with no room for another one it plays them all."""
        if self.platform == "ios" and self.number > 1:
            results.first_runs[self.platform].wait()
            if not build_slot.has_room():
                print(f"ios: no room for simulator {self.number}, the others play on", flush=True)
                return
        try:
            while True:
                try:
                    path = files.get_nowait()
                except queue.Empty:
                    return
                began = time.monotonic()
                self.launch(shows_welcome(path))
                results.first_runs[self.platform].set()
                try:
                    problem = self.play(path, site)
                except subprocess.TimeoutExpired:
                    problem = f"no end after {JOURNEY_LIMIT} s"
                text = f"{'FAIL' if problem else 'ok  '} {self.platform:7} {path.stem}  {time.monotonic() - began:.1f} s"
                if problem:
                    results.failed[self.platform].append(path.stem)
                    picture = self.out / f"{path.stem}-{self.platform}.png"
                    self.call("screenshot", str(picture))
                    # A turned simulator would fail the next one too.
                    self.call("rotate", "portrait")
                    text += f"\n     {problem}\n     {picture}"
                print(text, flush=True)
        except (NotStarted, subprocess.SubprocessError, OSError) as error:
            results.not_started[self.platform] = str(error)
        finally:
            results.first_runs[self.platform].set()
            if not self.options.keep:
                self.call("stop")


BUILDS = {"ios": [["./build.sh", "ios-build"]], "android": [["script/android.sh", "core"], ["script/android.sh", "build"]]}


def build(platforms: list[str]) -> bool:
    """Builds the apps at once; the last lines of a build that failed go to the standard error."""
    def make(platform: str) -> str | None:
        for command in BUILDS[platform]:
            done = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            if done.returncode:
                return f"{' '.join(command)} failed:\n" + "\n".join(done.stdout.splitlines()[-40:])
        return None

    with ThreadPoolExecutor() as pool:
        problems = [problem for problem in pool.map(make, platforms) if problem]
    print("\n".join(problems), file=sys.stderr, end="\n" if problems else "")
    return not problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("platforms", nargs="*", metavar="ios|android", help="both unless one is named")
    parser.add_argument("--only", action="append", metavar="JOURNEY", help="play only this journey; repeat for more")
    parser.add_argument("--build", action="store_true", help="build the apps first")
    parser.add_argument("--device", help="the simulator's kind or the apksim profile; with one platform")
    parser.add_argument("--os", help="the iOS version, such as 26.5")
    parser.add_argument("--lanes", type=int, default=2, help="apps of a platform that play at once (2)")
    parser.add_argument("--out", type=Path, default=ROOT / ".build/mobile-ui/journeys", help="where pictures of failures go")
    parser.add_argument("--keep", action="store_true", help="leave the apps running")
    options = parser.parse_args()
    platforms = options.platforms or list(PLATFORMS)
    if set(platforms) - set(PLATFORMS):
        parser.error(f"no such platform: {', '.join(sorted(set(platforms) - set(PLATFORMS)))}")
    if options.device and len(platforms) > 1:
        parser.error("--device needs one platform")
    files = sorted(JOURNEYS.glob("*.ui"))
    if options.only:
        unknown = set(options.only) - {path.stem for path in files}
        if unknown:
            parser.error(f"no such journey file: {', '.join(sorted(unknown))}")
        files = [path for path in files if path.stem in options.only]

    out = options.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if options.build and not build(platforms):
        return 2
    # The first call builds the tool, which several at once would do again.
    subprocess.run([TOOL, "status"], stdout=subprocess.DEVNULL, check=True)
    # One run at a time on this Mac: a run takes most of it.
    with build_slot.slot("play", f"mobile_journeys.py {' '.join(sys.argv[1:])}"):
        return play(options, platforms, files, out)


def play(options: argparse.Namespace, platforms: list[str], files: list[Path], out: Path) -> int:
    server = serve()
    site = f"http://127.0.0.1:{server.server_port}"
    started = time.monotonic()
    results = Results(platforms)
    try:
        threads = []
        for platform in platforms:
            waiting: queue.SimpleQueue = queue.SimpleQueue()
            for path in files:
                waiting.put(path)
            for number in range(1, min(options.lanes, len(files)) + 1):
                lane = Lane(platform, number, options, out)
                threads.append(threading.Thread(target=lane.play_all, args=(waiting, site, results)))
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
    finally:
        server.shutdown()
    status = 0
    for platform in platforms:
        failed = results.failed[platform]
        if platform in results.not_started:
            print(f"{platform}: the app did not start: {results.not_started[platform]}", file=sys.stderr)
            status = 2
            continue
        print(f"{platform}: {len(files) - len(failed)} of {len(files)} journeys passed")
        status = max(status, 1 if failed else 0)
    print(f"{time.monotonic() - started:.0f} s")
    return status


if __name__ == "__main__":
    sys.exit(main())
