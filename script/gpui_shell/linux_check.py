#!/usr/bin/env python3
"""The parity scenario on Linux (checks.py, docs/gpui-parity.md): the GPUI shell on the Chrome engine on the Linux
build host, on a virtual X display, from parity.py's profile fixture and pages. No accessibility API reaches the
shell there from a script, so presses go through the shell's control file, keys, text and clicks through the X
server as a person's do. Sign-ins go to a Secret Service of the run's own (oo7-daemon on a private session bus).

  script/gpui_shell/linux_check.py            run every step; the report is ~/Library/Caches/OpenArcParity/linux
  script/gpui_shell/linux_check.py STEP...    only these steps, after the ones they need (desktop_scenes.py)
  script/gpui_shell/linux_check.py --area=tabs,settings  only these areas' steps
  script/gpui_shell/linux_check.py --lanes=1   the whole run in one copy of the shell, not in several side by side
  script/gpui_shell/linux_check.py --ladybird  Ladybird's steps too, which a run leaves out unless they are named
  script/gpui_shell/linux_check.py --slowest=20  the last report's slowest steps and where their time went
  script/gpui_shell/linux_check.py --engine=webkit --gtk-scale=2  check the scaled GTK child inside the X11 holder
  script/gpui_shell/linux_check.py x11-tab-transfer    run the X11 Today-tab drag alone on a private Xvfb
  script/gpui_shell/linux_check.py --profile-extensions  check a closed profile before its first page opens

Needs `script/gpui_shell.sh linux-build` with the Chrome engine laid out, and `parity.py prepare` for the fixture.
"""

from __future__ import annotations

import hashlib
import re
import secrets
import shlex
import subprocess
import sys
import tempfile
import time
from contextlib import suppress
from pathlib import Path

import json

from checks import (AUTH_PORT, CHAT_MODELS, CHAT_SETTINGS, CHAT_STUB_PORT, CHAT_TOKEN_URL, EXTENSION, FIXTURE, HERE,
                    LANE, LANE_TAG, MAX_OPENAI_URL, PAGES, PLAIN_HOST_RULE, SIDE_PANEL_EXTENSION, STORE, WORK, Connection,
                    Driver, choice, lane_report, lane_token, profile_extension_steps, run, show_slowest, wait)

HOST = "wsl"
REMOTE = "$HOME/openarc-desktop"
# A lane (`checks.play_lanes`) has a display, a profile, downloads, buses and a control file of its own. The lanes share
# the pages and the servers, which their run starts.
DATA_NAME = f"parity-data{LANE_TAG}"
# The lanes' data stays in the host's memory: four fresh profiles at once are bursts of small writes, which WSL's disk on
# the laptop has lost before. Named without a link in the path: Chrome tells a profile by its resolved one.
LANE_MEMORY = "/dev/shm/openarc-check"
DATA = f"{LANE_MEMORY}/{DATA_NAME}" if LANE else f"{REMOTE}/{DATA_NAME}"
DOWNLOADS = f"openarc-desktop/parity-downloads{LANE_TAG}"
CONTROL = f"/tmp/openarc-parity-control{LANE_TAG}"
DISPLAY = f":{91 + LANE}"
PORT = 47731
# The run's own Secret Service, which keeps the sign-ins it saves.
BUS = f"/tmp/openarc-parity-bus{LANE_TAG}"
# The run's own input method's bus (ibus), and where the input method steps log the caret places it is told.
IBUS = f"/tmp/openarc-parity-ibus{LANE_TAG}"
IBUS_CURSOR_LOG = f"/tmp/openarc-parity-ibus-cursor{LANE_TAG}.log"
# How long the screen has to stay the same to count as still, and the longest a picture waits for that (a page can move
# for as long as it shows).
STILL = 0.15
SETTLE = 1.2


class Host(Connection):
    """The run's helper on the host (`host_shell.py`): commands and pictures over one connection."""

    def __init__(self) -> None:
        source = (HERE / "host_shell.py").read_text()
        super().__init__(["ssh", HOST, shlex.join(["python3", "-u", "-c", source])])


# The run's helper once it started; without one each command opens a connection of its own.
host: Host | None = None


def ssh(command: str, check: bool = True, timeout: int = 120) -> str:
    if host is not None:
        # The helper ends the command a little before this side stops waiting for its answer.
        answer = host.ask({"run": command, "timeout": timeout}, timeout + 10)
        result = subprocess.CompletedProcess(command, answer["code"], answer["out"], answer["err"])
        if result.returncode == 124 and result.stderr == "timed out":
            raise subprocess.TimeoutExpired(command[:120], timeout)
    else:
        result = subprocess.run(["ssh", HOST, command], capture_output=True, text=True, timeout=timeout)
    if check and result.returncode != 0:
        raise RuntimeError(f"{command[:120]}: {result.stderr.strip()[:400]}")
    return result.stdout


def ibus_engine(name: str) -> str:
    # The ibus CLI runs setxkbmap as well as contacting the daemon. Its display
    # must be the test server even when ssh has no DISPLAY or inherits another.
    # IBus 1.5 can exit 1 for libpinyin even after switching successfully.
    # In that case require the daemon to confirm the exact requested engine.
    cli = f"DISPLAY={DISPLAY} IBUS_ADDRESS=unix:path={IBUS} timeout 10 ibus engine"
    target = shlex.quote(name)
    return f'({cli} {target} || test "$({cli})" = {target})'


def x(command: str) -> str:
    try:
        return ssh(f"export DISPLAY={DISPLAY}; {command}")
    except (OSError, subprocess.SubprocessError) as error:
        raise RuntimeError("X11 command did not finish") from error


def webview_bounds(tree: str, visible: set[int], scale: int) -> list[str]:
    """Check the embedded GTK window, skipping its unrelated top-level helper windows."""
    parents = {}
    seen = 0
    problems = []
    for line in tree.splitlines():
        match = re.match(r"^( +)(0x[0-9a-fA-F]+) (.+?) +(\d+)x(\d+)([+-]\d+)([+-]\d+)\s", line)
        if not match:
            continue
        indent, xid, description, *geometry = match.groups()
        width, height, left, top = map(int, geometry)
        depth = len(indent)
        # xwininfo -tree indents each level by three spaces.
        parents[depth] = description, width, height
        # Restored background tabs can keep an unmapped window in a placeholder holder.
        if int(xid, 16) not in visible:
            continue
        parent = parents.get(depth - 3)
        if not parent or '("openarc" "Openarc")' not in description or '(has no name)' not in parent[0]:
            continue
        seen += 1
        # GTK sizes are whole logical units. Only the final partial unit may extend past the clip.
        if left or top or not (0 <= width - parent[1] < scale and 0 <= height - parent[2] < scale):
            problems.append(f"GTK page {width}x{height} at {left},{top} in {parent[1]}x{parent[2]} holder")
    return problems if seen else ["no embedded WebKitGTK window"]


class Linux(Driver):
    name = "linux"
    # Ladybird's process beside the Chrome engine (script/ladybird_linux.sh), laid out by linux-build.
    ladybird = True
    lanes = 4
    report = lane_report(WORK / "linux")
    site = f"openarc-parity.localhost:{PORT}"
    local_site = f"127.0.0.1:{PORT}"

    def __init__(self) -> None:
        self.token = lane_token() or "parity-" + secrets.token_hex(16)
        self.started = False
        self.home = ssh("echo $HOME").strip()
        self.data = DATA.replace("$HOME", self.home)
        self.downloads_folder = f"{self.home}/{DOWNLOADS}"

    # Whether the run loads the side panel's extension instead of the smoke test's (`side-panel` asked for).
    side_panel = False
    gtk_scale = 1
    # The pictures the host keeps until `collect`.
    pictures: dict[str, None] = {}

    def processes(self, action: str, *args) -> str:
        # The host need not have a checkout of the scenario scripts.
        source = (HERE / "linux_processes.py").read_text()
        command = shlex.join(["python3", "-", action, self.token, *map(str, args)])
        return ssh(f"{command} <<'PYTHON'\n{source}\nPYTHON")

    def start(self) -> None:
        global host
        self.log("Starting the shell on the fixture …")
        host = Host()
        self.pictures = {}
        if LANE:
            self.processes("lane", DISPLAY)
            self.started = True
        else:
            self.start_shared()
        try:
            self.start_fixture()
        except BaseException:
            self.stop()
            raise

    def start_shared(self) -> None:
        """What the run has once: the reservation of the layout, the pages and the servers."""
        self.processes("begin", DISPLAY, PORT, AUTH_PORT, CHAT_STUB_PORT)
        self.started = True
        try:
            self.start_servers()
        except BaseException:
            self.stop()
            raise

    def start_servers(self) -> None:
        ssh(f"mkdir -p {REMOTE}/parity-pages {REMOTE}/parity-extension")
        subprocess.run(["rsync", "-a", "--delete", f"{PAGES}/", f"{HOST}:openarc-desktop/parity-pages/"], check=True)
        subprocess.run(["rsync", "-a", "--delete", f"{EXTENSION}/", f"{HOST}:openarc-desktop/parity-extension/"],
                       check=True)
        subprocess.run(["rsync", "-a", "--delete", f"{SIDE_PANEL_EXTENSION}/",
                        f"{HOST}:openarc-desktop/parity-side-panel/"], check=True)
        subprocess.run(["scp", "-q", str(HERE / "chat_stub.py"), f"{HOST}:openarc-desktop/chat_stub.py"], check=True)
        ssh(f"export OPENARC_TEST_RUN={self.token}; "
            f"setsid -f python3 {REMOTE}/chat_stub.py {CHAT_STUB_PORT} >/dev/null 2>&1; "
            # A fresh page server each run, answering before the shell asks it for anything.
            f"(cd {REMOTE}/parity-pages && "
            f"setsid -f python3 -m http.server {PORT} --bind 127.0.0.1 >/dev/null 2>&1); "
            # The HTTP sign-in endpoint, beside it.
            f"(cd {REMOTE}/parity-pages && "
            f"setsid -f python3 auth_server.py {AUTH_PORT} >/dev/null 2>&1); "
            f"for i in $(seq 50); do timeout 2 curl -sf -o /dev/null http://127.0.0.1:{PORT}/blue.html && break; "
            f"sleep 0.2; done")

    def start_fixture(self) -> None:
        ssh((f"rm -rf {DATA}; " if LANE else "") + f"mkdir -p {DATA}/Session")
        with self.session_fixture(FIXTURE) as fixture:
            subprocess.run(["rsync", "-a", "--delete", f"{fixture}/", f"{HOST}:{self.data}/Session/"],
                           check=True)
        # The chat starts signed out on the stand-in model; the assistant's release stays from run to run in the single
        # copy's data, and a lane takes it from there.
        chat = f"{DATA}/chat/Chat"
        ssh(f"rm -rf {chat}; mkdir -p {chat}/Agent; "
            f"printf '%s' {shlex.quote(json.dumps(CHAT_MODELS))} > {chat}/Agent/models.json; "
            f"printf '%s' {shlex.quote(json.dumps(CHAT_SETTINGS))} > {chat}/Agent/settings.json; "
            f"[ -e {DATA}/chat/ChatAgent ] || [ ! -e {REMOTE}/parity-data/chat/ChatAgent ] || "
            f"cp -a {REMOTE}/parity-data/chat/ChatAgent {DATA}/chat/")
        ssh(f"export OPENARC_TEST_RUN={self.token}; "
            f"rm -rf {DATA}/Chrome {DATA}/keyrings {DATA}/system-open.log ~/{DOWNLOADS}; mkdir -p ~/{DOWNLOADS}; "
            f": > {CONTROL}; "
            f"rm -f {CONTROL}.out; "
            # Downloads go to the run's own folder, as Settings ▸ Downloads would send them.
            # In English, whatever the host's locale: the steps name controls by their English text.
            f"printf 'browser.settings.downloadDirectoryPath\\ttext\\t%s\\n"
            f"browser.settings.appLanguage\\ttext\\ten\\n' ~/{DOWNLOADS} > {DATA}/Preferences; "
            # A session bus and Secret Service of the run's own, with its keyring in the run's data.
            f"rm -f {BUS}; "
            f"setsid -f dbus-daemon --config-file=/usr/share/dbus-1/session.conf --address=unix:path={BUS} "
            f"--nofork >/dev/null 2>&1; sleep 0.5; "
            # The notifications the shell sends the desktop's notification server, which the bare session has none
            # of: the calls themselves are the evidence (system_notification).
            f"setsid -f dbus-monitor --address unix:path={BUS} \"interface='org.freedesktop.Notifications'\" "
            f"> {DATA}/notifications.log 2>&1; "
            # Its login keyring is unlocked with a password of the run's, as a desktop session's sign-in would.
            f"printf 'parity\\n' | DBUS_SESSION_BUS_ADDRESS=unix:path={BUS} XDG_DATA_HOME={DATA} "
            f"setsid -f ~/.cargo/bin/oo7-daemon --login >{DATA}/oo7.log 2>&1; sleep 1; "
            # An input method of the run's own on its display: ibus with its XIM bridge, on plain English keys until the
            # input method steps switch it to pinyin. GTK in Chrome talks to it over its own bus, GPUI through XIM.
            f"rm -f {IBUS}; DISPLAY={DISPLAY} DBUS_SESSION_BUS_ADDRESS=unix:path={BUS} "
            f"ibus-daemon --xim --panel=disable --daemonize --address=unix:path={IBUS}; sleep 2; "
            f"{ibus_engine('xkb:us::eng')}")
        self.launch_browser(f"--openarc-engine={self.engine}")

    def restart_with_preferences(self) -> None:
        self.close_control()
        self.processes("restart")
        ssh(f": > {CONTROL}; rm -f {CONTROL}.out")
        self.sent = 0
        self.launch_browser("")

    def x11_tab_transfer(self):
        """Move a real Today tab onto empty desktop. Both the JS realm and its embedded X windows must move."""
        name, title, nonce = "x11-tab-transfer", "Test tab move", secrets.token_hex(6)
        url = f"http://{self.local_site}/{name}.html?{nonce}"
        key = f"window.__oa_drag_{nonce}"
        before = None

        def need(ok, message):
            if not ok:
                raise RuntimeError(message)

        def marker(expression, expected):
            args = json.dumps(dict(expression=expression, returnByValue=True))
            need(self.command(f"page-devtools Runtime.evaluate {args}") == "ok", "DevTools unavailable")
            for _ in range(20):
                reply = self.command("page-devtools-answer")
                if reply != "pending":
                    answer = json.loads(reply)
                    need("exceptionDetails" not in answer and answer["result"]["value"] == expected,
                         "JS marker missing, stale or evaluated in another tab")
                    return
                time.sleep(0.15)
            raise RuntimeError("no JS marker reply")

        def surface(after):
            rows = [line.split(" ", 7) for line in self.command("windows").split("; ")]
            roles = [["0", "back"], ["1", "front"]] if after else [["0", "front"]]
            need([row[:2] for row in rows] == roles and all(len(row) == 8 for row in rows),
                 f"unexpected windows: {rows}")
            frame = tuple(round(float(v)) for v in rows[-1][3:7])
            session = json.loads(self.command("engine-session"))
            tab = next((t for t in session["tabs"] if t["id"] == session["selected"]), {})
            need(tab.get("url") == url and tab["engine"] == self.engine and tab["placement"] == "Temporary",
                 "wrong page, engine or tab placement")
            tree = x("LC_ALL=C xwininfo -root -tree")
            (self.report / f"{name}-{'after' if after else 'before'}.tree").write_text(tree)
            # Bare Xvfb: top-level, page holder, engine child. The title can be identical on both windows.
            parents = {}
            for line in tree.splitlines():
                match = re.match(r"^( +)(0x[\da-fA-F]+) .+? +(\d+)x(\d+)\S+ +\+(-?\d+)\+(-?\d+)\s*$", line)
                if not match:
                    continue
                indent, xid, *geometry = match.groups()
                w, h, left, top = map(int, geometry)
                parents[len(indent)] = xid, (left, top, w, h)
                if len(indent) != 11 or w < 200 or h < 140:
                    continue
                parent, bounds = parents[5]
                if max(abs(a - b) for a, b in zip(frame, bounds)) > 2:
                    continue
                if "Map State: IsViewable" not in x(f"LC_ALL=C xwininfo -id {xid}"):
                    continue
                rgb = x(f"import -window root -crop 1x1+{left + 80}+{top + 120} -depth 8 rgb:- | od -An -tu1")
                need(rgb.split() == ["22", "84", "144"], f"page pixel is {rgb.strip()!r}")
                return frame, parent, parents[8][0], xid
            raise RuntimeError("no viewable embedded page under the front window")

        def drag():
            nonlocal before
            need(self.started and re.fullmatch(r":[1-9]\d*", DISPLAY), "private fixture Xvfb required")
            html = f'<!doctype html><title>{title}</title><body style="background:#165490">Local page</body>'
            ssh(f"printf %s {shlex.quote(html)} > {REMOTE}/parity-pages/{name}.html")
            for line in (f"set-check-clipboard {url}", "action openarc::PasteUrlAsNewTab"):
                need(self.command(line) == "ok", f"failed: {line}")
            need(wait(lambda: self.state().get("shown") == title, 10), "local page did not open")
            self.shot(name + "-before")
            origin = surface(False)
            marker(f'{key}="{nonce}"', nonce)
            left, top, w, h = origin[0]
            ax, ay, aw, ah, scale = map(float, self.command(f"tab-anchor {title}").split())
            sx, sy = round(left + ax + aw * .48), round(top + ay + ah / 2)
            sw, sh = map(int, x("xdotool getdisplaygeometry").split())
            need(scale == 1 and ah > 0 and left < sx < sx + 14 < min(left + w, left + ax + aw)
                 and top < sy < top + h, "invalid tab anchor")
            ends = [(left + w + 42, sy), (left - 42, sy), (sx, top + h + 42), (sx, top - 42)]
            end = next(((a, b) for a, b in ends if 0 < a < sw - 1 and 0 < b < sh - 1), None)
            need(end and 0 < sx < sx + 14 < sw and 0 < sy < sh, "no room for a safe drag")
            # Start the drag inside the row before crossing a native child window.
            path = [(sx + 6, sy), (sx + 14, sy)]
            path += [(round(sx + 14 + (end[0] - sx - 14) * i / 12), round(sy + (end[1] - sy) * i / 12))
                     for i in range(1, 13)]
            moves = " ".join(f"mousemove {a} {b} sleep 0.085" for a, b in path)
            x(f"timeout 5 xdotool windowfocus --sync {origin[1]} && sleep 0.3")
            try:
                x(f"trap 'xdotool mouseup 1 || exit 1' EXIT; timeout 10 xdotool mousemove {sx} {sy} "
                  f"sleep 0.3 mousedown 1 sleep 0.22 {moves} sleep 0.12")
            except BaseException:
                x("xdotool mouseup 1")
                raise
            before = origin

        def check(state):
            need(before and state.get("url") == url, "missing transfer or wrong destination URL")
            marker(f'String({key})+"-after"', nonce + "-after")
            after = surface(True)
            need(after[1] != before[1] and after[2:] == before[2:], f"wrong X11 ancestry: {before} -> {after}")
            return []

        def checked(step):
            def run_step(*args):
                try:
                    return step(*args)
                except (ValueError, OverflowError, LookupError, AttributeError, TypeError, OSError) as error:
                    raise RuntimeError(f"invalid transfer data: {error}") from error
            return run_step

        return name, checked(drag), checked(check)

    def webview_geometry(self, _state: dict) -> list[str]:
        self.report.mkdir(parents=True, exist_ok=True)
        tree = x("LC_ALL=C xwininfo -root -tree")
        (self.report / "webview.tree").write_text(tree)
        visible = x("xdotool search --onlyvisible --class '^openarc$'")
        (self.report / "webview-visible.txt").write_text(visible)
        return webview_bounds(tree, {int(w) for w in visible.split()}, self.gtk_scale)

    def launch_browser(self, engine_flag: str) -> None:
        gtk = "GDK_SCALE=2 GDK_DPI_SCALE=0.5 " if self.gtk_scale == 2 and self.engine == "webkit" else ""
        ssh(f"export OPENARC_TEST_RUN={self.token}; "
            f"cd {REMOTE}/linux && env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET {gtk}DISPLAY={DISPLAY} NODEVICE_SELECT=1 OPENARC_DATA_DIR={DATA} "
            f"GTK_IM_MODULE=ibus IBUS_ADDRESS=unix:path={IBUS} XMODIFIERS=@im=ibus "
            # Every engine finds the build host's sound server (WSLg's, which plays on the laptop) through the runtime
            # folder: pointed at none, the run makes no sound. WebKitGTK's GStreamer plays into its stand-in sink, in
            # time; Chrome falls back to a stand-in output stream, which still measures what the page plays.
            "PULSE_SERVER=unix:/nonexistent OPENARC_PARITY_CLIPBOARD=off "
            # A download opened in the system's app is written here instead (`ui::downloads::open_with_system`).
            f"OPENARC_SYSTEM_OPEN_LOG={DATA}/system-open.log "
            f"OPENARC_SHELL_CONTROL={CONTROL} DBUS_SESSION_BUS_ADDRESS=unix:path={BUS} XDG_DATA_HOME={DATA} "
            f"OPENARC_CHAT_TOKEN_URL={CHAT_TOKEN_URL} OPENARC_CHAT_ROOT={DATA}/chat "
            f"OPENARC_MAX_OPENAI_URL={MAX_OPENAI_URL} "
            f"setsid -f sh -c {shlex.quote((HERE / 'linux_session.sh').read_text())} sh "
            f"./openarc --no-activate {engine_flag} --runtime-suffix=parity-check "
            f"--host-resolver-rules={shlex.quote(PLAIN_HOST_RULE)} "
            # Chrome loads one unpacked extension from the command line: the side panel's when its step runs.
            f"--load-extension={self.home}/openarc-desktop/"
            f"{'parity-side-panel' if self.side_panel else 'parity-extension'} "
            f"--apps-gallery-url={STORE}/ "
            f"--openarc-shell-log=debug --openarc-shell-log-file={REMOTE}/linux/parity-shell{LANE_TAG}.log "
            ">/dev/null 2>&1")
        if not wait(lambda: self.state().get("shown") is not None, 60):
            raise RuntimeError("the shell did not answer its control file")
        time.sleep(3)

    def stop(self) -> None:
        global host
        self.close_control()
        try:
            if self.started:
                if not LANE:
                    ssh(f"rm -rf {LANE_MEMORY}", check=False)
                self.processes("stop")
                self.started = False
        finally:
            if host is not None:
                host.close()
                host = None

    def data_file(self, name: str) -> tuple[str, str]:
        path = f"{self.data}/{name}"
        return path, path

    def host_file_head(self, path: str) -> str:
        return ssh(f"stat -c %s {shlex.quote(path)} 2>/dev/null && head -c 8 {shlex.quote(path)} | od -An -tx1 | tr -d ' \n'",
                   check=False).replace("\n", " ")

    def close_app_window(self, title: str) -> None:
        # The app's own Chrome, started with its folder.
        self.processes("web")
        time.sleep(2)

    def agent_command(self, arguments: str, session: str = "parity-check") -> list[str]:
        return ["ssh", HOST, f"cd {REMOTE}/linux && OPENARC_AGENT_SOCKET={DATA}/agent-parity-check.sock "
                             f"OPENARC_SESSION={session} timeout 120 ./openarc {arguments}"]

    def import_fixture(self, files: dict[str, str]) -> str:
        home = f"{self.data}/import-home"
        ssh(f"rm -rf {home}")
        for path, text in files.items():
            target = f"{home}/{path}"
            ssh(f"mkdir -p {shlex.quote(target.rsplit('/', 1)[0])} && printf '%s' {shlex.quote(text)} > {shlex.quote(target)}")
        return home

    control_host = HOST
    control_file = CONTROL

    def shot(self, name: str) -> None:
        self.report.mkdir(parents=True, exist_ok=True)
        output = self.report / f"{name}.png"
        output.unlink(missing_ok=True)
        if host is not None:
            # The host keeps the frame of this moment and writes it while the run goes on; `collect` fetches it.
            self.pictures.pop(name, None)
            host.ask({"grab": name, "still": STILL, "most": SETTLE, "display": DISPLAY}, SETTLE + 20)
            self.pictures[name] = None
            return
        # Stream this frame directly. A failed import must not pick up an old file on either host.
        try:
            frame = subprocess.run(["ssh", HOST, f"DISPLAY={DISPLAY} timeout 20 import -window root png:-"],
                                   capture_output=True, check=True, timeout=60).stdout
        except (OSError, subprocess.SubprocessError) as error:
            raise RuntimeError(f"{name}: no picture from the host") from error
        if not frame.startswith(b"\x89PNG\r\n\x1a\n") or not frame.endswith(b"\0\0\0\0IEND\xaeB\x60\x82"):
            raise RuntimeError(f"{name}: incomplete picture from the host")
        output.write_bytes(frame)

    def rest(self, most: float) -> None:
        if host is None:
            time.sleep(most)
        else:
            # What was sent has to reach the shell and show before a still screen says that it is done.
            time.sleep(min(most, 0.12))
            host.ask({"still": STILL, "most": max(most - 0.12, 0), "display": DISPLAY}, most + 20)

    def fetch(self, names: list[str]) -> dict[str, str]:
        """Brings pictures the host kept into the report, in one transfer, each checked against the host's sum."""
        folder = host.ask({"folder": True}, 20)["folder"]
        kept = host.ask({"pictures": names}, 120)["pictures"]
        problems = {name: "no picture from the host" for name in names if name not in kept}
        with tempfile.TemporaryDirectory(dir=self.report) as temporary:
            # The names go on the input: there can be more of them than a command line holds.
            files = "".join(f"{name}.png\n" for name in kept)
            result = subprocess.run(["rsync", "-a", "--files-from=-", f"{HOST}:{folder}/", f"{temporary}/"], input=files,
                                    capture_output=True, text=True, timeout=300)
            for name, digest in kept.items():
                frame = Path(temporary) / f"{name}.png"
                if not frame.is_file() or hashlib.sha256(frame.read_bytes()).hexdigest() != digest:
                    problems[name] = f"picture transfer failed ({result.returncode})"
                    continue
                frame.replace(self.report / f"{name}.png")
        for name in names:
            self.pictures.pop(name, None)
        return problems

    def collect(self) -> dict[str, str]:
        names = list(self.pictures) if host is not None else []
        try:
            return self.fetch(names) if names else {}
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            return {name: f"no picture from the host ({type(error).__name__})" for name in names}

    def screen_picture(self, name: str) -> Path | None:
        self.shot(name)
        if name in self.pictures and self.fetch([name]):
            return None
        picture = self.report / f"{name}.png"
        return picture if picture.is_file() else None

    def picture_origin(self) -> tuple[int, int]:
        # `shot` takes the whole screen.
        left, top, _, _ = self.window()
        return left, top

    def window(self) -> tuple[int, int, int, int]:
        """The shell's window: left, top, width, height on the screen. It is the largest shown window short of the
        whole screen (pop-ups are smaller)."""
        listing = x("for w in $(xdotool search --onlyvisible --name '' 2>/dev/null); do "
                    "xdotool getwindowgeometry --shell $w | tr '\\n' ' '; echo; done")
        best = None
        for line in listing.splitlines():
            values = dict(part.split("=", 1) for part in line.split() if "=" in part)
            try:
                left, top, width, height = (int(values[key]) for key in ("X", "Y", "WIDTH", "HEIGHT"))
            except (KeyError, ValueError):
                continue
            if width < 1600 and (best is None or width * height > best[2] * best[3]):
                best = (left, top, width, height)
        if best is None:
            raise RuntimeError("no visible browser window on the test display")
        return best

    def take_keyboard(self) -> None:
        left, top, _, _ = self.window()
        x(f"xdotool mousemove {left + 100} {top + 700} click 1")
        time.sleep(0.5)

    def click_page(self, fx: float, fy: float) -> None:
        left, top, width, height = self.window()
        x(f"xdotool mousemove {left + int(width * fx)} {top + int(height * fy)} click 1")

    def click_point(self, x: float, y: float, scale: float) -> None:
        left, top, _, _ = self.window()
        self.x_click(left + round(x * scale), top + round(y * scale))

    def right_click_page(self, fx: float, fy: float) -> None:
        left, top, width, height = self.window()
        x(f"xdotool mousemove {left + int(width * fx)} {top + int(height * fy)} click 3")

    def right_click_point(self, x_point: float, y_point: float, scale: float) -> None:
        left, top, _, _ = self.window()
        x(f"xdotool mousemove {left + round(x_point * scale)} {top + round(y_point * scale)} click 3")

    def drag_point(self, start: tuple[float, float], end: tuple[float, float], scale: float) -> None:
        left, top, _, _ = self.window()
        (x1, y1), (x2, y2) = [(left + round(x * scale), top + round(y * scale)) for x, y in (start, end)]
        steps = " ".join(f"mousemove {x1 + (x2 - x1) * i // 8} {y1 + (y2 - y1) * i // 8} sleep 0.05"
                         for i in range(1, 9))
        x(f"xdotool mousemove {x1} {y1} mousedown 1 sleep 0.2 {steps} sleep 0.2 mouseup 1")

    def hover_page(self, fx: float, fy: float) -> None:
        left, top, width, height = self.window()
        x(f"xdotool mousemove {left + int(width * fx)} {top + int(height * fy)}")

    # The X server's own pointer, as every click here: the server finds the window under it.
    def person_click(self, x_point: float, y_point: float, scale: float, button: str = "left") -> None:
        left, top, _, _ = self.window()
        number = 3 if button == "right" else 1
        x(f"xdotool mousemove {left + round(x_point * scale) - 3} {top + round(y_point * scale) - 3} sleep 0.1 "
          f"mousemove {left + round(x_point * scale)} {top + round(y_point * scale)} sleep 0.15 click {number}")

    def person_move(self, x_point: float, y_point: float, scale: float) -> None:
        left, top, _, _ = self.window()
        self.move_in_steps(left + round(x_point * scale), top + round(y_point * scale))

    def person_move_page(self, fx: float, fy: float) -> None:
        left, top, width, height = self.window()
        self.move_in_steps(left + int(width * fx), top + int(height * fy))

    def move_in_steps(self, to_x: int, to_y: int) -> None:
        location = dict(part.split("=", 1) for part in x("xdotool getmouselocation --shell").split() if "=" in part)
        from_x, from_y = int(location.get("X", to_x)), int(location.get("Y", to_y))
        steps = " ".join(f"mousemove {from_x + (to_x - from_x) * i // 12} {from_y + (to_y - from_y) * i // 12} sleep 0.03"
                         for i in range(1, 13))
        x(f"xdotool {steps}")

    def person_drag(self, start: tuple[float, float], end: tuple[float, float], scale: float) -> None:
        self.drag_point(start, end, scale)

    def window_origin(self) -> tuple[int, int]:
        left, top, _, _ = self.window()
        return left, top

    def moves_windows(self) -> bool:
        # The run's own Xvfb has no window manager, and nothing else moves a window for a drag.
        return False

    def control_tab(self) -> None:
        x("xdotool keydown ctrl sleep 0.2 key Tab sleep 0.6 keyup ctrl")

    def control_tab_held(self) -> None:
        x("xdotool keydown ctrl sleep 0.2 key Tab")

    def release_control(self) -> None:
        x("xdotool keyup ctrl")

    def x_click(self, x_position: int, y_position: int) -> None:
        x(f"xdotool mousemove {x_position} {y_position} click 1")

    def type_text(self, text: str) -> None:
        x(f"xdotool type --delay 30 {shlex.quote(text)}")

    def key(self, name: str) -> None:
        x(f"xdotool key {shlex.quote(name)}")

    def tools_windows_shown(self) -> list[str]:
        search = "xdotool search --maxdepth 2 --onlyvisible --name '^(DevTools|Web Inspector)' 2>/dev/null"
        listing = x(f"for w in $({search}); do xdotool getwindowname $w; done")
        return [line for line in listing.splitlines() if line.strip()]

    def drag_page(self, start: tuple[float, float], end: tuple[float, float]) -> None:
        left, top, width, height = self.window()
        (x1, y1), (x2, y2) = [(left + int(width * fx), top + int(height * fy)) for fx, fy in (start, end)]
        steps = " ".join(f"mousemove {x1 + (x2 - x1) * i // 10} {y1 + (y2 - y1) * i // 10} sleep 0.04"
                         for i in range(1, 11))
        x(f"xdotool mousemove {x1} {y1} mousedown 1 sleep 0.2 {steps} sleep 0.2 mouseup 1")

    def ime_compose(self, fx: float, fy: float, keys: str) -> None:
        """A click into the field, ibus switched to pinyin, the keys typed: the composition stays open. The caret
        places ibus is told meanwhile go to a log (`ime_spot`)."""
        self.click_page(fx, fy)
        time.sleep(0.5)
        self.processes("cursor")
        ssh(f"export OPENARC_TEST_RUN={self.token}; "
            f"(setsid -f dbus-monitor --address unix:path={IBUS} \"member='SetCursorLocation'\" "
            f"\"member='SetCursorLocationRelative'\" > {IBUS_CURSOR_LOG} 2>&1); "
            f"{ibus_engine('libpinyin')}")
        time.sleep(0.5)
        x(f"xdotool type --delay 80 {shlex.quote(keys)}")
        time.sleep(1.5)

    def ime_spot(self) -> tuple[int, int] | None:
        """The last caret place ibus was told for its candidates, on the screen."""
        log = ssh(f"cat {IBUS_CURSOR_LOG}", check=False)
        calls = [call for call in log.split("method call") if "SetCursorLocation" in call]
        # Relative coordinates cannot be compared directly with the field on screen.
        if not calls or "member=SetCursorLocationRelative" in calls[-1]:
            return None
        numbers = [int(line.split()[-1]) for line in calls[-1].splitlines() if line.strip().startswith("int32")]
        return (numbers[0], numbers[1]) if len(numbers) >= 2 else None

    def ime_commit(self) -> None:
        x("xdotool key space")
        time.sleep(1)
        self.processes("cursor")
        ssh(f"export OPENARC_TEST_RUN={self.token}; "
            f"{ibus_engine('xkb:us::eng')}")

    def dialog_windows(self, title: str) -> list[str]:
        # xdotool search misses UTF-8 titles such as Archive's em dash. getwindowname reads the full title.
        matches = x("for w in $(xdotool search --onlyvisible --name ''); do "
                    f'if [ "$(xdotool getwindowname "$w")" = {shlex.quote(title)} ]; then echo "$w"; fi; done')
        return [window for window in matches.splitlines() if window.isdecimal()]

    def system_dialog(self, title: str) -> bool:
        return bool(self.dialog_windows(title))

    def system_dialog_shot(self, title: str, name: str) -> None:
        # The whole screen, which the dialog is on.
        self.shot(name)

    def close_system_dialog(self, title: str) -> None:
        # Escape through the X server's keyboard, to the dialog given the keyboard first. `key --window` presses it
        # through the keyboard while the window has the focus and releases it with an event sent to the window once
        # the press took the focus away (a dialog that closes on the press): the server then holds Escape down and
        # repeats it into whatever window has the keyboard next, which closed the next step's location bar.
        for window in self.dialog_windows(title):
            x(f"xdotool windowfocus {window} && sleep 0.2 && xdotool key Escape")
        # Chrome gives its page the keyboard once the dialog is gone, a moment after it closes.
        wait(lambda: not self.system_dialog(title), 5)
        time.sleep(2)
        # With no window manager the keyboard stays with no window once the dialog that held it is gone, where a
        # desktop gives it back to the window below: back to the shell's (the largest shown window short of the screen).
        listing = x("for w in $(xdotool search --onlyvisible --name '' 2>/dev/null); do "
                    "printf '%s ' $w; xdotool getwindowgeometry --shell $w | tr '\\n' ' '; echo; done")
        best = None
        for line in listing.splitlines():
            window, _, rest = line.partition(" ")
            values = dict(part.split("=", 1) for part in rest.split() if "=" in part)
            try:
                width, height = int(values["WIDTH"]), int(values["HEIGHT"])
            except (KeyError, ValueError):
                continue
            if width < 1600 and (best is None or width * height > best[1]):
                best = (window, width * height)
        if best:
            x(f"xdotool windowfocus {best[0]}")

    def system_notification(self, title: str, image: bool = True) -> list[str]:
        # A Notify call on the session bus: OpenArc's name, its icon and desktop entry, the title and the site's icon.
        calls = ssh(f"cat {DATA}/notifications.log", check=False).split("method call")
        call = next((call for call in reversed(calls) if "member=Notify" in call and f'"{title}"' in call), "")
        if not call:
            return [f"no Notify call for {title!r} on the session bus"]
        wanted = ['string "OpenArc"', 'string "openarc"', 'string "desktop-entry"']
        wanted += ['string "image-path"'] if image else []
        return [f"the Notify call lacks {part}" for part in wanted if part not in call]

    def hidden_browser(self) -> list[str]:
        # Every top-level window of the screen: its map state and class.
        listing = x("for w in $(xwininfo -root -children | awk '/^ +0x/{print $1}'); do "
                    "printf '%s %s %s\\n' $w \"$(xwininfo -id $w | awk '/Map State/{print $3}')\" "
                    "\"$(xprop -id $w WM_CLASS 2>/dev/null | cut -d= -f2)\"; done")
        chrome = [line for line in listing.splitlines() if "chrom" in line.lower()]
        problems = [f"Chrome's window shows: {line}" for line in chrome if " IsViewable " in line]
        if not any(" IsUnMapped " in line for line in chrome):
            problems.append(f"no hidden Chrome window among {listing.splitlines()!r}")
        return problems

    def sandbox(self) -> list[str]:
        renderers = self.processes("renderers")
        lines = [line.split() for line in renderers.splitlines() if line.strip()]
        if not lines:
            return ["no renderer runs"]
        return [f"renderer {pid}: seccomp {seccomp}, --no-sandbox {flag}" for pid, seccomp, flag in lines
                if seccomp != "2" or flag != "0"]

    def upload_file(self) -> str:
        path = f"{self.data}/parity-upload.txt"
        ssh(f"printf 'parity' > {shlex.quote(path)}")
        return path

    def printed_pdf(self) -> bool:
        return ssh(f"ls {shlex.quote(self.downloads_folder)} | grep -c ' [0-9]*\\.pdf$'", check=False).strip() not in ("", "0")

    def system_opened(self) -> list[str]:
        return ssh(f"cat {DATA}/system-open.log 2>/dev/null", check=False).splitlines()

    def downloaded(self, path: str) -> bool:
        return ssh(f"test -s {shlex.quote(path)} && echo yes", check=False).strip() == "yes"

    def chat_callback(self, target: str) -> None:
        ssh(f"curl -s -o /dev/null --max-time 10 {shlex.quote('http://127.0.0.1:1455' + target)}", check=False)


if __name__ == "__main__":
    if show_slowest(Linux.report, sys.argv[1:]):
        sys.exit()
    Linux.side_panel = "side-panel" in sys.argv[1:]
    driver = Linux()
    # `--engine=webkit` runs the system's web view's steps on it (checks.webview_scenario).
    arguments = sys.argv[1:]
    driver.engine = next((argument.split("=", 1)[1] for argument in arguments if argument.startswith("--engine=")),
                         "chrome")
    if "--gtk-scale=2" in arguments:
        driver.gtk_scale = 2
    steps = None
    if "--profile-extensions" in arguments:
        steps = lambda d: profile_extension_steps(d, lambda: ssh(f'mkdir "{DATA}/Chrome/Profile 1"'))
    run(driver, choice(arguments), steps=steps)
