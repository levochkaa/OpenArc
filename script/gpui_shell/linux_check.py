#!/usr/bin/env python3
"""The parity scenario on Linux (docs/gpui-parity.md): the GPUI shell on the Chrome engine on the Linux build host,
on a virtual X display, from parity.py's profile fixture and pages. No accessibility API reaches the shell there
from a script, so presses go through the shell's control file (`OPENARC_SHELL_CONTROL`, `ui/window/control.rs`),
keys and text through the X server as a person's do, and each step checks what the window shows (the control
file's `state`) and keeps a screenshot.

  script/gpui_shell/linux_check.py            run every step; the report is ~/Library/Caches/OpenArcParity/linux
  script/gpui_shell/linux_check.py STEP...    run those steps only, in the scenario's order

Needs `script/gpui_shell.sh linux-build` with the Chrome engine laid out, and `parity.py prepare` for the fixture.
"""

from __future__ import annotations

import json
import shlex
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORK = Path.home() / "Library" / "Caches" / "OpenArcParity"
FIXTURE = WORK / "fixture" / "Session"
REPORT = WORK / "linux"
HOST = "wsl"
REMOTE = "$HOME/openarc-desktop"
DATA = f"{REMOTE}/parity-data"
CONTROL = "/tmp/openarc-parity-control"
DISPLAY = ":91"
PORT = 47731
SITE = f"openarc-parity.localhost:{PORT}"


def ssh(command: str, check: bool = True, timeout: int = 120) -> str:
    result = subprocess.run(["ssh", HOST, command], capture_output=True, text=True, timeout=timeout)
    if check and result.returncode != 0:
        raise RuntimeError(f"{command[:120]}: {result.stderr.strip()[:400]}")
    return result.stdout


def log(message: str) -> None:
    print(f"[linux] {message}", flush=True)


def x(command: str) -> None:
    ssh(f"export DISPLAY={DISPLAY}; {command}", check=False)


def type_text(text: str) -> None:
    x(f"xdotool type --delay 30 {shlex.quote(text)}")


def key(*keys: str) -> None:
    x("xdotool key " + " ".join(shlex.quote(k) for k in keys))


class Shell:
    def __init__(self) -> None:
        self.sent = 0

    def start(self) -> None:
        log("Starting the shell on the fixture …")
        ssh(f"pkill -f '^{REMOTE.replace('$HOME', '/home/[^/]*')}/linux/chrome-engine/' || true", check=False)
        time.sleep(2)
        ssh(f"mkdir -p {DATA}/Session {REMOTE}/parity-pages")
        subprocess.run(["rsync", "-a", "--delete", f"{FIXTURE}/", f"{HOST}:openarc-desktop/parity-data/Session/"],
                       check=True)
        pages = HERE / "parity" / "pages"
        subprocess.run(["rsync", "-a", "--delete", f"{pages}/", f"{HOST}:openarc-desktop/parity-pages/"], check=True)
        ssh(f"rm -rf {DATA}/Chrome; : > {CONTROL}; rm -f {CONTROL}.out; "
            # A fresh page server each run, answering before the shell asks it for anything.
            f"pkill -f '^python3 -m http.server {PORT}'; (cd {REMOTE}/parity-pages && "
            f"setsid -f python3 -m http.server {PORT} --bind 127.0.0.1 >/dev/null 2>&1); "
            f"for i in $(seq 50); do timeout 2 curl -sf -o /dev/null http://127.0.0.1:{PORT}/blue.html && break; "
            f"sleep 0.2; done; "
            # Anchored, so pgrep does not find the shell running this command, whose line names Xvfb too.
            f"pgrep -f '^Xvfb {DISPLAY}( |$)' >/dev/null || (setsid -f Xvfb {DISPLAY} -screen 0 1600x1000x24 >/dev/null 2>&1; sleep 1); "
            f"cd {REMOTE}/linux && env DISPLAY={DISPLAY} NODEVICE_SELECT=1 OPENARC_DATA_DIR={DATA} "
            f"OPENARC_SHELL_CONTROL={CONTROL} setsid -f ./openarc --no-activate --openarc-engine=chrome "
            f"--openarc-shell-log=debug --openarc-shell-log-file={REMOTE}/linux/parity-shell.log >/dev/null 2>&1")
        if not self.wait(lambda: self.state().get("shown") is not None, 60):
            raise RuntimeError("the shell did not answer its control file")
        time.sleep(3)

    def command(self, line: str, timeout: float = 10) -> str:
        self.sent += 1
        number = self.sent
        ssh(f"printf '%s\\n' {shlex.quote(line)} >> {CONTROL}")
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            out = ssh(f"cat {CONTROL}.out 2>/dev/null", check=False)
            for answer in out.splitlines():
                head, _, rest = answer.partition(" ")
                if head == str(number):
                    return rest
            time.sleep(0.2)
        raise RuntimeError(f"no answer to {line}")

    def state(self) -> dict:
        try:
            return json.loads(self.command("state", timeout=5))
        except (RuntimeError, json.JSONDecodeError):
            return {}

    @staticmethod
    def wait(condition, seconds: float) -> bool:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if condition():
                return True
            time.sleep(0.5)
        return False

    def shot(self, name: str) -> None:
        REPORT.mkdir(parents=True, exist_ok=True)
        ssh(f"DISPLAY={DISPLAY} timeout 20 import -window root /tmp/linux-{name}.png", check=False)
        subprocess.run(["scp", "-q", f"{HOST}:/tmp/linux-{name}.png", str(REPORT / f"{name}.png")], check=False)

    def take_keyboard(self) -> None:
        """A click on the sidebar's empty end takes the keyboard from the page, as a person's click does."""
        geometry = ssh(f"export DISPLAY={DISPLAY}; w=$(xdotool search --name '' 2>/dev/null | while read w; do "
                       f"[ \"$(xwininfo -id $w 2>/dev/null | awk '/Width:/{{print $2}}')\" = 1280 ] && echo $w && break; "
                       f"done); xdotool getwindowgeometry --shell $w", check=False)
        values = dict(line.split("=", 1) for line in geometry.split() if "=" in line)
        left, top = int(values.get("X", 162)), int(values.get("Y", 90))
        x(f"xdotool mousemove {left + 100} {top + 700} click 1")
        time.sleep(0.5)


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


def scenario(shell: Shell) -> list[tuple[str, object]]:
    """The parity scenario's steps without the pointer's, each an action and what the window then shows."""
    press = lambda line: lambda: shell.command(line)  # noqa: E731

    def open_location(address: str):
        def run():
            shell.take_keyboard()
            shell.command("action openarc::OpenLocation")
            time.sleep(1.0)
            key("ctrl+a")
            type_text(address)
            key("Return")
        return run

    def find(text: str):
        def run():
            shell.take_keyboard()
            shell.command("action openarc::FindInPage")
            time.sleep(1.0)
            type_text(text)
        return run

    def command_bar():
        shell.take_keyboard()
        shell.command("action openarc::NewTab")

    return [
        ("window", lambda: None, dict(shown=lambda title: bool(title), sidebar=True)),
        ("favorite-select", press("press-tab Red"), dict(shown="Red")),
        ("select-pinned", press("press-tab Green"), dict(shown="Green")),
        ("select-temporary", press("press-tab Orange"), dict(shown="Orange")),
        ("rename-select", press("press-tab Violet"), dict(shown="Violet")),
        ("command-bar", command_bar, dict(command_bar=True)),
        ("command-bar-typed", lambda: type_text("47731"), dict(command_bar=True)),
        ("command-bar-closed", lambda: key("Escape"), dict(command_bar=False)),
        ("pinned-away", press("press-tab Blue"), dict(shown="Blue")),
        ("pinned-away-loaded", open_location(f"{SITE}/violet.html"),
         dict(url=lambda url: url.endswith("/violet.html"), command_bar=False)),
        ("folder-collapse", press("press-folder Untitled"), dict(pinned=lambda rows: "Untitled (closed)" in rows)),
        ("folder-expand", press("press-folder Untitled"), dict(pinned=lambda rows: "Untitled (open)" in rows)),
        ("pinned-collapse", press("press-space-header"), dict(pinned_collapsed=True)),
        ("pinned-expand", press("press-space-header"), dict(pinned_collapsed=False)),
        ("select-article", press("press-tab A Long Article"), dict(shown=lambda title: title.startswith("A Long"))),
        ("reload", press("action openarc::Reload"), dict(shown=lambda title: title.startswith("A Long"))),
        ("slow-loading", open_location(f"{SITE}/slow.html"), dict(url=lambda url: url.endswith("/slow.html"))),
        ("find-typed", find("lorem"), dict(find_bar=True)),
        ("find-closed", lambda: key("Escape"), dict(find_bar=False)),
        ("sidebar-hide", press("action openarc::ToggleSidebar"), dict(sidebar=False)),
        ("sidebar-show", press("action openarc::ToggleSidebar"), dict(sidebar=True)),
        ("next-space", press("action openarc::NextSpace"), dict(space="Work", shown="Gray")),
        ("previous-space", press("action openarc::PreviousSpace"), dict(space=lambda title: title != "Work")),
        ("next-tab", press("action openarc::NextTab"), dict(shown=lambda title: bool(title))),
        ("close-tab", press("action openarc::CloseTab"), dict(shown=lambda title: title is not None)),
        ("audio-playing", open_location(f"{SITE}/audio.html"), dict(url=lambda url: url.endswith("/audio.html"))),
        ("downloads", press("action openarc::ViewDownloads"), dict(downloads=lambda count: count is not None)),
        # The Library takes the sidebar's place on its Downloads, then leaves and comes back on the section used last.
        ("library-closed", press("action openarc::ViewLibrary"), dict(library=None)),
        ("library-open", press("action openarc::ViewLibrary"), dict(library="Downloads")),
        ("library-spaces", press("action openarc::ManageSpaces"), dict(library="Spaces")),
    ]


def main() -> None:
    names = set(sys.argv[1:])
    shell = Shell()
    shell.start()
    results = []
    for name, action, wanted in scenario(shell):
        if names and name not in names:
            continue
        before = shell.state()
        action()
        time.sleep(1.5)
        state = shell.state()
        problems = expect(state, **wanted)
        # A step whose state takes a moment (a page loading) gets a little longer.
        if problems:
            time.sleep(3)
            state = shell.state()
            problems = expect(state, **wanted)
        shell.shot(name)
        results.append({"name": name, "ok": not problems, "problems": problems, "before": before, "state": state})
        log(f"{name:24} {'ok' if not problems else 'FAILED: ' + '; '.join(problems)}")
    REPORT.mkdir(parents=True, exist_ok=True)
    (REPORT / "results.json").write_text(json.dumps(results, indent=1, ensure_ascii=False))
    failed = [result["name"] for result in results if not result["ok"]]
    log(f"{len(results) - len(failed)} of {len(results)} steps passed; report {REPORT}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
