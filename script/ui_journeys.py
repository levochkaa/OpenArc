#!/usr/bin/env python3
"""Plays the regression journeys written as `openarc ui run` files, in OpenArc's own interface.

    script/ui_journeys.py                                  # the Debug build, in a background copy of its own
    script/ui_journeys.py --app PATH/OpenArc.app           # another build
    script/ui_journeys.py --only tabs-close-button-closes-tab
    script/ui_journeys.py --socket S --cli PATH/openarc    # a copy that already runs for checks, on any system

`script/regression/journeys/<journey id>.ui` plays that journey of `script/regression/journeys.json`. In a file
`{site}` is where the fixture pages are served and `{host}` the same without the scheme; a `coverage` line fails when
something in sight takes a click and has no role or name, and every file ends with one.

The clicks and keys are sent inside the app: no screen access, no pointer, nothing comes to the front. That a control
takes the system's own click or key stays with the checks that press it with the real pointer.

Exit status: 0 when every journey passed, 1 when one failed, 2 when the copy did not start. Standard library only.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "script"))
JOURNEYS = ROOT / "script/regression/journeys"
PAGES = ROOT / "script/gpui_shell/parity/pages"
DEBUG_APP = ROOT / ".build/xcode/Build/Products/Debug/OpenArc.app"
# Chromium takes every name under localhost to the loopback; localhost itself would show the developer toolbar.
HOST = "openarc-check.localhost"
# One journey takes seconds; past this the app hangs.
JOURNEY_LIMIT = 60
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
        """Back to one browser window without tabs, menus or Settings."""
        for _ in range(4):
            windows = self.json("ui", "windows")["windows"]
            snapshot = self.call("ui", "snapshot", "--ids").stdout
            if "browser.settings.pane." in snapshot:
                self.call("ui", "press", "Mod+W")
            elif len(windows) > 1 or "browser.command." in snapshot:
                self.call("ui", "press", "Escape")
            else:
                break
        for tab in self.json("tabs") or []:
            self.call("close", tab["id"])


def commands(path: Path, site: str) -> str:
    text = path.read_text(encoding="utf-8")
    return text.replace("{site}", site).replace("{host}", site.partition("://")[2]) + "\ncoverage\n"


def play(copy: Copy, path: Path, site: str) -> str | None:
    """Plays one file; what went wrong, or None."""
    steps = copy.json("ui", "run", "-", stdin=commands(path, site))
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


def start_copy(app: Path, out: Path):
    """A background copy with its own bundle id, data and socket, as the smoke test starts one."""
    import smoke_test

    smoke_test.COPY_DIR = out / "copy"
    smoke_test.COPY_BUNDLE_ID = "com.levochkaa.OpenArc.journeys"
    smoke_test.COPY_NAME = "OpenArc Journeys"
    instance = smoke_test.Instance(app, out, smoke_test.find_identity(),
                                   ROOT / "script/smoke_test/fixtures/extension", "chrome")
    instance.prepare({})
    # The files name controls by their English titles.
    instance._write_default("AppleLanguages", "-array", "en")
    instance.launch()
    instance.wait_ready()
    return instance


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--app", type=Path, default=DEBUG_APP, help="the OpenArc.app to copy (Mac)")
    parser.add_argument("--socket", help="the agent socket of a copy that already runs for checks")
    parser.add_argument("--cli", help="its command line tool, with --socket")
    parser.add_argument("--only", action="append", metavar="JOURNEY", help="play only this journey; repeat for more")
    parser.add_argument("--out", type=Path, help="where logs and pictures of failures go")
    parser.add_argument("--keep", action="store_true", help="leave the copy running")
    options = parser.parse_args()
    if bool(options.socket) != bool(options.cli):
        parser.error("--socket and --cli go together")

    files = sorted(JOURNEYS.glob("*.ui"))
    if options.only:
        unknown = set(options.only) - {path.stem for path in files}
        if unknown:
            parser.error(f"no such journey file: {', '.join(sorted(unknown))}")
        files = [path for path in files if path.stem in options.only]

    out = (options.out or Path(tempfile.mkdtemp(prefix="openarc-journeys-"))).resolve()
    out.mkdir(parents=True, exist_ok=True)
    from smoke_test import FixtureServer

    server = FixtureServer(PAGES)
    site = f"http://{HOST}:{server.port}"
    instance = None

    def fresh() -> Copy:
        nonlocal instance
        if options.socket:
            return Copy(options.socket, options.cli)
        if instance:
            instance.stop()
            instance.clean()
        instance = start_copy(options.app.resolve(), out)
        return Copy(instance.socket, str(instance.cli_path))

    failures = []
    started = time.monotonic()
    try:
        try:
            copy = fresh()
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            print(f"The copy did not start: {error}", file=sys.stderr)
            return 2
        for index, path in enumerate(files):
            began = time.monotonic()
            try:
                copy.clear()
                problem = play(copy, path, site)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                problem = str(error)
            print(f"{'FAIL' if problem else 'ok  '} {path.stem}  {time.monotonic() - began:.1f} s", flush=True)
            if problem:
                failures.append(path.stem)
                print(f"     {problem}", flush=True)
                picture = out / f"{path.stem}.png"
                try:
                    copy.call("ui", "screenshot", str(picture))
                    print(f"     {picture}", flush=True)
                    # What a failed journey left behind must not fail the next.
                    if index + 1 < len(files):
                        copy = fresh()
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
