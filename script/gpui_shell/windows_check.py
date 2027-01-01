#!/usr/bin/env python3
"""The parity scenario on Windows (checks.py, docs/gpui-parity.md): the GPUI shell on the Chrome engine on the
Windows laptop, in the signed-in user's session, from parity.py's profile fixture and pages. Presses go through the
shell's control file; clicks, keys and text are posted to the shell's windows by `windows_check.ps1`, which runs in
that session, and screenshots are of the shell's own windows only. The run keeps to its own data folder, download
folder and sign-ins (`--runtime-suffix`), which it takes out of the credential store at the end.

  script/gpui_shell/windows_check.py            run every step; the report is ~/Library/Caches/OpenArcParity/windows
  script/gpui_shell/windows_check.py STEP...    only these steps, after the ones they need (desktop_scenes.py)
  script/gpui_shell/windows_check.py --area=tabs,settings  only these areas' steps
  script/gpui_shell/windows_check.py --lanes=1   the whole run in one copy of the shell, not in several side by side
  script/gpui_shell/windows_check.py --ladybird  Ladybird's steps too, which a run leaves out unless they are named
  script/gpui_shell/windows_check.py --slowest=20  the last report's slowest steps and where their time went
  script/gpui_shell/windows_check.py --profile-extensions  check a closed profile before its first page opens

  script/gpui_shell/windows_check.py --engine=webkit --page-keys  Ctrl+, handled by the page, then by Settings
  script/gpui_shell/windows_check.py --split-keys  switch split panes from the sidebar and the page
  script/gpui_shell/windows_check.py --lost-backdrop  another program takes Mica from the window: back once, then solid
  script/gpui_shell/windows_check.py --portrait  check the Portrait card over the page (requires Pillow)

Needs `script/gpui_shell.sh windows-build` with the Chrome engine laid out, and `parity.py prepare` for the fixture.
The pages are served from the Linux build host (`wsl`), which shares the laptop's loopback (mirrored networking),
on the port the fixture's tabs name, as linux_check.py serves them: the two checks run one at a time.
"""

from __future__ import annotations

import base64
import hashlib
import os
import re
import secrets
import subprocess
import sys
import tempfile
import time

import json
import shlex
from pathlib import Path

import journeys
from checks import (ALONE, AUTH_PORT, CHAT_MODELS, CHAT_SETTINGS, CHAT_STUB_PORT, CHAT_TOKEN_URL, EXTENSION, FIXTURE, HERE,
                    LANE, LANE_TAG, MAX_OPENAI_URL, PAGES, PLAIN_HOST_RULE, SIDE_PANEL_EXTENSION, STORE, WORK, Connection,
                    Driver, choice, lane_report, lane_token, profile_extension_steps, run, show_slowest, verify_engine, wait)

WSL = "wsl"
WIN = "win"
# windows-build's layout. A lane (`checks.play_lanes`) plays in a copy of it, OpenArcGPUI-<number>, whose files are hard
# links to the layout's (`lay_out_lane`): windows_check.ps1 tells the copies' processes, tasks and files by their folder.
LAYOUT = "/mnt/c/Users/lev/OpenArcGPUI"
FOLDER = rf"C:\Users\lev\OpenArcGPUI{LANE_TAG}"
# The same folder from the Linux build host, which writes the run's files and the control file there.
MOUNT = f"{LAYOUT}{LANE_TAG}"
# The run's data folder; `OPENARC_WINDOWS_CHECK_DATA` names another when a scanner holds a file of the usual one.
DATA = os.environ.get("OPENARC_WINDOWS_CHECK_DATA", "check-data")
DOWNLOADS = "check-downloads"
CONTROL = "check-control.txt"
# The chat's folder for the run (`OPENARC_CHAT_ROOT`): its chats in `Chat`, the assistant in `ChatAgent`, which stays
# from run to run.
CHAT = "check-chat"
# The fixture's tabs name this port, which linux_check.py's server uses too: run one check at a time.
PORT = 47731
SUFFIX = f"parity-check{LANE_TAG}"
# Windows' virtual keys.
KEYS = {"Return": "13", "Escape": "27", "Tab": "9", "v": "86", "space": "32", "Down": "40", "Up": "38",
        "BackSpace": "8", "Left": "37", "Right": "39", "Home": "36", "Prior": "33", "Next": "34", "equal": "187",
        "minus": "189", **{f"F{number}": str(0x6F + number) for number in range(1, 13)}}


def key_press(name: str) -> tuple[str, str]:
    """A key as xdotool names it (`ctrl+shift+t`, `F5`, `alt+Left`): its virtual key and its modifiers for
    windows_check.ps1 (`ctrl+shift`)."""
    *modifiers, key = name.split("+")
    code = str(ord(key.upper())) if len(key) == 1 and key.isalnum() else KEYS[key]
    return code, "+".join(modifiers)


def powershell_words(words: tuple[str, ...]) -> str:
    return " ".join("'" + word.replace("'", "''") + "'" for word in words)


def program_words(words: tuple[str, ...]) -> str:
    """The words for a program Windows PowerShell starts: it passes a double quote on only when it is escaped."""
    return powershell_words(tuple(word.replace('"', '\\"') for word in words))


def shutdown_reply(action: str, result: subprocess.CompletedProcess[str]) -> str:
    """A desktop task can forward PowerShell errors on stdout. Keep only known replies and error codes."""
    reply = result.stdout.strip()
    if result.returncode == 0:
        if action == "close" and reply == "closing":
            return reply
        if action == "stop" and (reply == "stopped" or re.fullmatch(r"forced=[0-9]+", reply)):
            return reply
    output = reply + "\n" + result.stderr
    reason = "unexpected-reply" if reply else "stderr" if result.stderr.strip() else "no-reply"
    for marker, code in (
        ("unverified process in this Windows layout", "owner-unverified"),
        ("not this check's data folder", "owner-mismatch"),
        ("the shell has no window", "window-missing"),
        ("Get-CimInstance", "process-query"),
        ("StartTime.ToFileTimeUtc", "process-time"),
        ("schtasks.exe", "scheduled-task"),
    ):
        if marker in output:
            reason = code
            break
    return f"{reason}, exit={result.returncode}"


POSTED_INPUT = {
    "click": "clicked", "rclick": "right-clicked", "drag": "dragged", "move": "moved",
    "wheel": "scrolled", "wheel-delta": "scrolled", "key": "pressed", "text": "typed",
}


# What the run's helper does in the desktop session; the rest starts apps, switches the keyboard's input method or drags
# from a window of its own, in a process of its own.
HELPED = {
    "adopt", "all-windows", "backdrop", "click", "close", "drag", "file-dialog", "file-dialog-choose", "focused", "front-restore",
    "key", "move", "pip-shot", "pointer", "processes", "rclick", "real-click", "real-close-titled", "real-drag",
    "real-input", "real-move", "screen-shot", "settle", "shot", "text", "titled", "titled-capture", "titled-close",
    "titled-shot", "wheel", "wheel-delta", "window-info", "windows",
}
# What takes the laptop's pointer, keyboard or front, or needs the window over the others on the screen.
PERSON = {"drag-in", "emoji", "ime-commit", "ime-compose", "pip-shot", "pointer", "real-click", "real-close-titled",
          "real-drag", "real-input", "real-move", "screen-shot"}
# How long the window has to stay the same to count as still, and the longest a picture waits for that (a page can move
# for as long as it shows), in milliseconds.
STILL = 150
SETTLE = 1200


class Helper(Connection):
    """The run's helper in the desktop session (`windows_check.ps1 serve`), which answers on the laptop's loopback."""

    def __init__(self, port: int, token: str) -> None:
        # Forwarded by the SSH server itself: no shell of the laptop's stands between.
        super().__init__(["ssh", "-W", f"127.0.0.1:{port}", WIN])
        try:
            self.send(token)
            if self.answer(30).get("output") != "ready":
                raise RuntimeError("the desktop session's helper is not ready")
        except BaseException:
            self.close()
            raise


# The run's helper once it started; without one each action takes a connection, a PowerShell and a scheduled task.
helper: Helper | None = None


def start_helper(log) -> None:
    global helper
    token = secrets.token_hex(16)
    answer = windows("helper", token).strip()
    found = re.fullmatch(r"port ([0-9]+)", answer)
    try:
        if not found:
            raise RuntimeError(answer or "no answer")
        helper = Helper(int(found[1]), token)
    except (OSError, RuntimeError) as error:
        log(f"no helper in the desktop session, each action starts its own: {error}")


def stop_helper() -> None:
    global helper
    if helper is not None:
        helper.close()
        helper = None


def ssh(host: str, command: str, check: bool = True, timeout: int = 120, *,
        shutdown: str | None = None, posted: str | None = None) -> str:
    # Windows answers errors in its console code page.
    try:
        result = subprocess.run(["ssh", host, command], capture_output=True, text=True, errors="replace", timeout=timeout)
    except (subprocess.TimeoutExpired, OSError) as error:
        if posted:
            raise RuntimeError(f"{posted} input transport failed") from None
        if shutdown:
            return "timeout" if isinstance(error, subprocess.TimeoutExpired) else "ssh-unavailable"
        raise
    return confirmed(result, command, check, shutdown, posted)


def confirmed(result: subprocess.CompletedProcess[str], command: str, check: bool, shutdown: str | None,
              posted: str | None) -> str:
    if shutdown:
        return shutdown_reply(shutdown, result)
    # A scheduled task can forward a PowerShell error in stdout even on exit 0.
    # Never echo the command or reply here: either can contain the text typed.
    if posted and (result.returncode or result.stdout.strip() != POSTED_INPUT[posted]):
        raise RuntimeError(f"Windows did not confirm {posted} input")
    if check and result.returncode != 0:
        raise RuntimeError(f"{command[:120]}: {(result.stderr or result.stdout).strip()[:400]}")
    return result.stdout


def windows(action: str, *arguments: str, timeout: int = 60) -> str:
    """A `windows_check.ps1` action on the laptop; each argument stays one, spaces and all."""
    shutdown = action if action in ("close", "stop") else None
    posted = action if action in POSTED_INPUT else None
    if not ALONE and action in PERSON:
        raise RuntimeError(f"a lane does not take the laptop's input ({action}): name the step in alone_steps")
    if helper is not None and action in HELPED:
        try:
            answer = helper.ask({"action": action, "arguments": arguments}, timeout)
        except RuntimeError:
            # Whether it did this is not known: this action fails, and those after it start their own.
            stop_helper()
            if shutdown:
                return "timeout"
            raise RuntimeError(f"{action}: the desktop session's helper did not answer") from None
        result = subprocess.CompletedProcess(action, int(answer["failed"]), answer["output"], "")
        return confirmed(result, action, False, shutdown, posted)
    quoted = powershell_words(arguments)
    return ssh(WIN, f"$env:OPENARC_DATA_DIR = '{FOLDER}\\{DATA}'; "
                    f"$env:OPENARC_SHELL_CONTROL = '{FOLDER}\\{CONTROL}'; "
                    f"$env:OPENARC_CHAT_ROOT = '{FOLDER}\\{CHAT}'; "
                    f"$env:OPENARC_CHAT_TOKEN_URL = '{CHAT_TOKEN_URL}'; "
                    f"$env:OPENARC_MAX_OPENAI_URL = '{MAX_OPENAI_URL}'; "
                    # A download opened in the system's app is written here instead (`ui::downloads::open_with_system`).
                    f"$env:OPENARC_SYSTEM_OPEN_LOG = '{FOLDER}\\{DATA}\\system-open.log'; "
                    # Settings ▸ Passwords takes Windows Hello as given in the check's debug build, and Copy keeps
                    # the password in the shell instead of on the person's clipboard.
                    "$env:OPENARC_PARITY_AUTHENTICATION = 'allow'; $env:OPENARC_PARITY_CLIPBOARD = 'off'; "
                    f"powershell -NoProfile -ExecutionPolicy Bypass -File {FOLDER}\\windows_check.ps1 {action} {quoted}",
               check=False, timeout=timeout, shutdown=shutdown, posted=posted)


def wire_text(text: str) -> str:
    """Text for windows_check.ps1's arguments: a title in another script (Chrome's dialogs follow the system's
    language) goes as base64 of its UTF-8, which ssh and the scheduled task pass unharmed; so does one with a space,
    which the scheduled task would split into two arguments."""
    if text.isascii() and " " not in text:
        return text
    return "b64:" + base64.b64encode(text.encode()).decode()


# Lays a lane's copy of the layout out, in Python on the build host: a hard link for each file of the program and its
# engines. A link whose file windows-build replaced is made again, and a file it took away goes.
LAY_OUT = """
import os, sys
layout, lane = sys.argv[1:]

def files(root):
    paths = [os.path.join(root, name) for name in (os.listdir(root) if os.path.isdir(root) else [])
             if name.endswith((".exe", ".dll")) or name.startswith("filter-list-")
             or name in ("Credits.html", "windows_check.ps1")]
    for engine in ("chrome-engine", "ladybird"):
        for folder, _, names in os.walk(os.path.join(root, engine)):
            paths += [os.path.join(folder, name) for name in names]
    return {os.path.relpath(path, root) for path in paths}

wanted = files(layout)
for name in files(lane) - wanted:
    os.unlink(os.path.join(lane, name))
for name in wanted:
    source, path = os.path.join(layout, name), os.path.join(lane, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if os.path.lexists(path):
        if os.path.samefile(path, source):
            continue
        os.unlink(path)
    os.link(source, path)
"""


class Windows(Driver):
    name = "windows"
    report = lane_report(WORK / "windows")
    lanes = 4
    # The laptop has one pointer, one window in front, one keyboard layout and one system dialog for the screen to share:
    # what uses them plays with no other copy around, and `windows` refuses them in the lanes.
    alone_steps = frozenset({
        "page-shortcut", "floating-dark-page", "floating-light-page", "floating-theme-space", "split-ring", "person-page",
        "extension-button", "file-kept", "keys-ctrl-h", "download-viewer-closed", "display-share-page", "link-status",
        "ime-page", "pip-manual-playing-enter", "pip-controls-shown", "ladybird-drop-text", "ladybird-drop-link",
        "ladybird-shortcut", "ladybird-history-back",
    }) | frozenset(journeys.POINTER_STEP + name for name in journeys.names_on("windows"))
    site = f"openarc-parity.localhost:{PORT}"
    local_site = f"127.0.0.1:{PORT}"
    downloads_folder = f"{FOLDER}\\{DOWNLOADS}"
    # Whether the run loads the side panel's extension instead of the smoke test's (`side-panel` asked for).
    side_panel = False
    _ladybird: bool | None = None

    @property
    def ladybird(self) -> bool:
        """Whether Ladybird's process (script/ladybird_windows.sh) is laid out beside the shell by windows-build."""
        if self._ladybird is None:
            self._ladybird = ssh(WSL, f"test -f {MOUNT}/ladybird/bin/openarc-ladybird.exe && echo yes",
                                 check=False).strip() == "yes"
        return self._ladybird

    server_run: str | None = None
    launched = False

    def servers(self, action: str, token: str, *args) -> None:
        # Both runners serve the same ports on WSL. Reserve them before changing their fixtures.
        source = (HERE / "linux_processes.py").read_text()
        command = shlex.join(["python3", "-", action, token, *map(str, args)])
        ssh(WSL, f"{command} <<'PYTHON'\n{source}\nPYTHON")

    def start(self) -> None:
        self.log("Starting the shell on the fixture …")
        if LANE:
            self.server_run = lane_token()
            self.lay_out_lane()
        else:
            self.start_shared()
        self.pictures = {}
        try:
            self.start_fixture()
        except BaseException:
            self.stop()
            raise

    def lay_out_lane(self) -> None:
        result = subprocess.run(["ssh", WSL, f"python3 - {LAYOUT} {MOUNT}"], input=LAY_OUT, text=True,
                                capture_output=True, timeout=120)
        if result.returncode:
            raise RuntimeError(f"could not lay the lane out: {result.stderr.strip()[-400:]}")
        if windows("idle").strip() != "idle":
            raise RuntimeError("the lane's layout is busy")

    def start_shared(self) -> None:
        """What the run has once: the reservation of the ports, the pages and the servers on the build host."""
        if not re.fullmatch(r"check-data(?:-[a-zA-Z0-9_-]+)?", DATA):
            raise RuntimeError("expected a check-data subfolder")
        if windows("idle").strip() != "idle":
            raise RuntimeError("Windows layout is busy or the check helper is out of date")
        token = "windows-" + secrets.token_hex(16)
        self.servers("begin", token, ":0", PORT, AUTH_PORT, CHAT_STUB_PORT)
        self.server_run = token
        try:
            self.start_servers()
        except BaseException:
            self.stop()
            raise

    def start_servers(self) -> None:
        ssh(WSL, "mkdir -p openarc-desktop/windows-pages")
        subprocess.run(["rsync", "-a", "--delete", f"{PAGES}/", f"{WSL}:openarc-desktop/windows-pages/"], check=True)
        subprocess.run(["scp", "-q", str(HERE / "chat_stub.py"), f"{WSL}:openarc-desktop/chat_stub.py"], check=True)
        ssh(WSL, f"export OPENARC_TEST_RUN={self.server_run}; "
                 f"setsid -f python3 $HOME/openarc-desktop/chat_stub.py {CHAT_STUB_PORT} >/dev/null 2>&1; "
                 # A fresh page server each run on the shared loopback, answering before the shell asks it.
                 f"(cd openarc-desktop/windows-pages && "
                 f"setsid -f python3 -m http.server {PORT} --bind 127.0.0.1 >/dev/null 2>&1); "
                 # The HTTP sign-in endpoint, beside it.
                 f"(cd openarc-desktop/windows-pages && "
                 f"setsid -f python3 auth_server.py {AUTH_PORT} >/dev/null 2>&1); "
                 f"for i in $(seq 50); do timeout 2 curl -sf -o /dev/null http://127.0.0.1:{PORT}/blue.html && break; "
                 f"sleep 0.2; done")

    def start_fixture(self) -> None:
        self.keep_crashes(previous=True)
        self.forget_sign_ins()
        ssh(WSL, f"rm -rf {MOUNT}/{DATA} {MOUNT}/{DOWNLOADS} {MOUNT}/check-extension; "
                 f"mkdir -p {MOUNT}/{DATA}/Session {MOUNT}/{DOWNLOADS} {MOUNT}/check-extension; "
                 f": > {MOUNT}/{CONTROL}; rm -f {MOUNT}/check-control.out {MOUNT}/front-state.txt")
        with self.session_fixture(FIXTURE) as fixture:
            subprocess.run(["rsync", "-rt", f"{fixture}/", f"{WSL}:{MOUNT}/{DATA}/Session/"], check=True)
        # Chrome loads one unpacked extension from the command line: the side panel's when its step runs.
        extension = SIDE_PANEL_EXTENSION if self.side_panel else EXTENSION
        subprocess.run(["rsync", "-rt", f"{extension}/", f"{WSL}:{MOUNT}/check-extension/"], check=True)
        if self.engine == "webkit":
            # The profile's web view pages get the smoke test extension from the library of extensions for system web
            # view pages (`webkit_pages::page_extensions`), which WebView2 loads from its folder as from Chromium's.
            record = [{"id": "openarc-smoke-test@parity", "name": "OpenArc Smoke Test", "isEnabled": True,
                       "source": "firefoxAddons", "directory": f"{FOLDER}\\check-extension",
                       "allowsPrivateBrowsing": True, "grantedPermissions": ["tabs", "storage"],
                       "grantedMatchPatterns": ["http://127.0.0.1/*"]}]
            library = f"{MOUNT}/{DATA}/Chrome/Default/WebKit Extensions"
            ssh(WSL, f"mkdir -p '{library}' && printf '%s' {shlex.quote(json.dumps(record))} > '{library}/extensions.json'")
        # The chat starts signed out on the stand-in model, which answers on the shared loopback.
        chat = f"{MOUNT}/{CHAT}/Chat"
        # Exercise pi's native Windows shell even on hosts that also have Git Bash.
        settings = dict(CHAT_SETTINGS, defaultTools=["-bash", "+powershell"])
        ssh(WSL, f"rm -rf {chat}; mkdir -p {chat}/Agent; "
                 f"printf '%s' {shlex.quote(json.dumps(CHAT_MODELS))} > {chat}/Agent/models.json; "
                 f"printf '%s' {shlex.quote(json.dumps(settings))} > {chat}/Agent/settings.json; "
                 # A lane without the assistant's release takes the single copy's.
                 f"[ -e {MOUNT}/{CHAT}/ChatAgent ] || [ ! -e {LAYOUT}/{CHAT}/ChatAgent ] || "
                 f"cp -r {LAYOUT}/{CHAT}/ChatAgent {MOUNT}/{CHAT}/")
        downloads = self.downloads_folder.replace("\\", "\\\\")
        # English, whatever the laptop's language: the steps name controls by their English text.
        ssh(WSL, f"printf 'browser.settings.downloadDirectoryPath\\ttext\\t%s\\n"
                 f"browser.settings.appLanguage\\ttext\\ten\\n' '{downloads}' "
                 f"> {MOUNT}/{DATA}/Preferences")
        start_helper(self.log)
        self.launch_browser(f"--openarc-engine={self.engine}")

    def restart_with_preferences(self) -> None:
        self.close_control()
        if windows("close").strip() != "closing":
            raise RuntimeError("the test window did not accept the close request")
        self.wait_for_exit()
        if windows("stop").strip() != "stopped":
            raise RuntimeError("the test browser did not stop cleanly")
        self.launched = False
        ssh(WSL, f": > {MOUNT}/{CONTROL}; rm -f {MOUNT}/check-control.out")
        self.sent = 0
        self.launch_browser("")

    def launch_browser(self, engine_flag: str) -> None:
        # The run makes no sound: Chrome's pages play into a stand-in output stream, which still measures
        # what they play (WebView2 gets the switch from the launcher's environment).
        arguments = (f"arg:{engine_flag} --runtime-suffix={SUFFIX} "
                     f"--load-extension={FOLDER}\\check-extension --apps-gallery-url={STORE}/ --disable-audio-output "
                     # Windows PowerShell hands a quote on to a program only behind a backslash.
                     f'--host-resolver-rules=\\"{PLAIN_HOST_RULE}\\"')
        started = windows("start", f"{FOLDER}\\openarc.exe", arguments).strip()
        self.log(started)
        if started != "started":
            raise RuntimeError(started or "Windows shell did not start")
        self.launched = True
        if not wait(lambda: self.state().get("shown") is not None, 90):
            raise RuntimeError("the shell did not answer its control file")
        self.rest(3)

    def wait_for_exit(self) -> None:
        """The shell's processes leave after its window closes; what stays is told apart by `stop`."""
        wait(lambda: not windows("processes").strip(), 8)

    def stop(self) -> list[str]:
        self.close_control()
        if self.server_run is None:
            return []
        try:
            return self.stop_fixture() if self.launched else []
        finally:
            stop_helper()
            self.launched = False
            # A lane's servers are its run's.
            if not LANE:
                self.servers("stop", self.server_run)
            self.server_run = None

    def stop_fixture(self) -> list[str]:
        # The keyboard as it was, if an input method's step left it switched, and the window in front before the
        # first key pressed with the system's keyboard.
        windows("ime-restore")
        windows("front-restore")
        closed = windows("close").strip()
        self.wait_for_exit()
        self.refuse_listening()
        # What kept the shell alive, if it did not leave: its visible windows, for the run's log.
        left = [line.split("\t")[2:] for line in windows("all-windows").splitlines() if "\tvisible\t" in line]
        stop_helper()
        stopped = windows("stop", "helper").strip()
        if stopped != "stopped" and left:
            self.log(f"windows left at the stop: {left}")
        problems = self.keep_crashes()
        if closed != "closing":
            problems.append(f"could not confirm the window close request ({closed})")
        if stopped != "stopped":
            problems.append(f"the shell did not exit cleanly ({stopped or 'no reply'})")
        self.forget_sign_ins()
        return problems

    def keep_crashes(self, previous: bool = False) -> list[str]:
        """Separate the previous session's dumps from failures during the current check."""
        report = self.report / "previous" if previous else self.report
        report.mkdir(parents=True, exist_ok=True)
        problems = []
        folders = [
            ("Chrome", f"{MOUNT}/{DATA}/Chrome/Crashpad/reports", "crashes"),
            ("WebView2", f"{MOUNT}/{DATA}/WebView2/EBWebView/Crashpad/reports", "webview-crashes"),
        ]
        patterns = " ".join(f"{folder}/*.dmp" for _, folder, _ in folders)
        dumps = ssh(WSL, f"ls -1 {patterns} 2>/dev/null", check=False).splitlines()
        for engine, folder, destination in folders:
            found = [dump for dump in dumps if Path(dump).parent == Path(folder)]
            if not found:
                continue
            crashes = report / destination
            crashes.mkdir(mode=0o700, parents=True, exist_ok=True)
            problems.append(f"{engine} wrote {len(found)} crash report(s)")
            self.log(problems[-1])
            for dump in found:
                copied = subprocess.run(["scp", "-q", f"{WSL}:{dump}", str(crashes)], check=False)
                if copied.returncode:
                    problems.append(f"could not retrieve a {engine} crash report")
        log = report / "openarc-stderr.log"
        result = subprocess.run(["scp", "-q", f"{WSL}:{MOUNT}/openarc-stderr.log", str(log)],
                                check=False, capture_output=True)
        if result.returncode or not log.is_file():
            problems.append("could not retrieve the shell's standard error")
        elif re.search(r"FATAL:|panicked at|Check failed:", log.read_text(errors="replace")):
            problems.append("fatal error in openarc-stderr.log")
        return problems

    def forget_sign_ins(self) -> None:
        """The run's sign-ins leave the credential store, which only the desktop session can open."""
        if not re.fullmatch(r"parity-check(-[0-9]+)?", SUFFIX) or not re.fullmatch(r"check-data(?:-[a-zA-Z0-9_-]+)?", DATA):
            raise RuntimeError("expected the parity check's suffix and data folder")
        # Only enumerate exact namespaces. Profile directories in this fixture supply the same IDs as
        # password_prompt::profile_namespace, even if a profile's window has closed.
        folders = ssh(WSL, f"for root in {MOUNT}/{DATA}/Chrome {MOUNT}/{DATA}/Session; do "
                           "if [ -d \"$root\" ]; then find \"$root\" -mindepth 1 -maxdepth 1 -type d "
                           "-name 'Profile *' -printf '%f\\0' || exit 1; fi; done")
        profiles = sorted({name for name in folders.split("\0") if re.fullmatch(r"Profile [1-9][0-9]*", name)})
        for namespace in ["", *(f".profile-{name.encode().hex()}" for name in profiles)]:
            prefix = f"openarc-password{namespace}.runtime-{SUFFIX}:"
            if windows("forget-credentials", prefix).strip() not in ("cleared", "none"):
                raise RuntimeError("could not confirm removal of the check's sign-ins")

    def import_fixture(self, files: dict[str, str]) -> str:
        home = f"{MOUNT}/{DATA}/import-home"
        ssh(WSL, f"rm -rf {home}")
        for path, text in files.items():
            target = f"{home}/{path}"
            ssh(WSL, f"mkdir -p {shlex.quote(target.rsplit('/', 1)[0])} && "
                     f"printf '%s' {shlex.quote(text)} > {shlex.quote(target)}")
        return f"{FOLDER}\\{DATA}\\import-home"

    def data_file(self, name: str) -> tuple[str, str]:
        return f"{FOLDER}\\{DATA}\\{name}", f"{MOUNT}/{DATA}/{name}"

    def host_file_head(self, path: str) -> str:
        return ssh(WSL, f"stat -c %s {shlex.quote(path)} 2>/dev/null && head -c 8 {shlex.quote(path)} | od -An -tx1 | "
                        "tr -d ' \\n'", check=False).replace("\n", " ")

    def close_app_window(self, title: str) -> None:
        self.close_system_dialog(title)
        wait(lambda: not self.system_dialog(title), 5)
        self.rest(1)

    def agent_command(self, arguments: str, session: str = "parity-check") -> list[str]:
        return ["ssh", WIN, f"$env:OPENARC_AGENT_SOCKET = '{FOLDER}\\{DATA}\\agent-{SUFFIX}.sock'; "
                            f"$env:OPENARC_SESSION = '{session}'; "
                            # A desktop program: PowerShell waits for it and takes what it prints only through a pipe.
                            f"& '{FOLDER}\\openarc.exe' {arguments} 2>&1 | Out-String"]

    def agent_call(self, *arguments: str, stdin: str | None = None) -> subprocess.CompletedProcess:
        quoted = program_words(arguments)
        if stdin is None:
            command = self.agent_command(quoted, session="")
        else:
            # PowerShell hands a program its own input only from a pipe, in ASCII unless told otherwise.
            text = base64.b64encode(stdin.encode()).decode()
            *host, script = self.agent_command(quoted, session="")
            setting, _, call = script.partition("& ")
            command = [*host, f"{setting}$OutputEncoding = [Text.UTF8Encoding]::new($false); [Text.Encoding]::UTF8"
                              f".GetString([Convert]::FromBase64String('{text}')) | & {call}"]
        return subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8",
                              errors="replace", timeout=60)

    control_host = WSL
    control_file = f"{MOUNT}/{CONTROL}"

    def capture(self, name: str, action: str, *args: str, remote_name: str | None = None) -> Path:
        """Keep only a frame confirmed by this action. The same report and Windows paths can outlive a run."""
        output = self.report / f"{name}.png"
        remote = f"{FOLDER}\\shot-{remote_name or name}.png"
        try:
            output.unlink(missing_ok=True)
            self.report.mkdir(parents=True, exist_ok=True)
            if action == "emoji":
                reply = self.person_input(action, *args, remote)
            elif action == "screen-shot":
                reply = self.while_away(action, remote)
            else:
                reply = windows(action, *args, remote).strip()
            receipt = re.fullmatch(r"saved ([0-9a-fA-F]{64})", reply)
            if not receipt:
                raise RuntimeError(f"{action} did not confirm a capture: {reply!r}")
            with tempfile.TemporaryDirectory(dir=self.report) as temp:
                frame = Path(temp) / "frame.png"
                source = remote.replace("\\", "/")
                result = subprocess.run(["scp", "-q", f"{WIN}:{source}", str(frame)], timeout=30, check=False)
                if result.returncode or hashlib.sha256(frame.read_bytes()).hexdigest() != receipt[1].lower():
                    raise RuntimeError(f"{action} transfer failed or the frame changed")
                frame.replace(output)
        except (OSError, subprocess.SubprocessError) as error:
            raise RuntimeError(f"{action} capture failed: {error}") from error
        return output

    # The pictures the laptop keeps until `collect`: the sum each was confirmed with.
    pictures: dict[str, str] = {}

    def shot(self, name: str) -> None:
        self.pictures.pop(name, None)
        if helper is None:
            self.capture(name, "shot")
            return
        (self.report / f"{name}.png").unlink(missing_ok=True)
        # The laptop keeps the frame of this moment while the run goes on; `collect` fetches it.
        reply = windows("settle", str(STILL), str(SETTLE), f"{FOLDER}\\shot-{name}.png").strip()
        receipt = re.fullmatch(r"saved ([0-9a-fA-F]{64})", reply)
        if not receipt:
            raise RuntimeError(f"no confirmed picture: {reply!r}")
        self.pictures[name] = receipt[1].lower()

    def collect(self) -> dict[str, str]:
        """Brings the pictures the laptop kept into the report, in one transfer, each checked against its sum."""
        kept, self.pictures = self.pictures, {}
        if not kept:
            return {}
        problems = {}
        self.report.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=self.report) as temporary:
            # The names go on the input: there can be more of them than a command line holds.
            files = "".join(f"shot-{name}.png\n" for name in kept)
            try:
                result = subprocess.run(["rsync", "-rt", "--files-from=-", f"{WSL}:{MOUNT}/", f"{temporary}/"],
                                        input=files, capture_output=True, text=True, timeout=300).returncode
            except (OSError, subprocess.SubprocessError) as error:
                result = type(error).__name__
            for name, digest in kept.items():
                frame = Path(temporary) / f"shot-{name}.png"
                if not frame.is_file() or hashlib.sha256(frame.read_bytes()).hexdigest() != digest:
                    problems[name] = f"picture transfer failed ({result})"
                    continue
                frame.replace(self.report / f"{name}.png")
        return problems

    def rest(self, most: float) -> None:
        # What was sent has to reach the shell and show before a still window says that it is done.
        time.sleep(min(most, 0.12) if helper else most)
        if helper is not None and most > 0.12:
            windows("settle", str(STILL), str(round((most - 0.12) * 1000)))

    def screen_picture(self, name: str) -> Path | None:
        # PrintWindow omits the desktop behind translucent popups, so it cannot verify screen composition.
        try:
            return self.capture(name, "screen-shot")
        except RuntimeError as error:
            self.log(f"{name}: {error}")
            return None

    def picture_origin(self) -> tuple[int, int]:
        # `window-info` ends with `client=<x>,<y>`: the content's place in a picture of the whole window.
        info = windows("window-info")
        found = re.search(r"client=(-?\d+),(-?\d+)", info)
        if not found:
            raise RuntimeError(f"no client origin in {info.strip()!r}")
        return int(found[1]), int(found[2])

    def system_dialog(self, title: str) -> bool:
        return windows("titled", wire_text(title)).strip().startswith("shown")

    def system_dialog_shot(self, title: str, name: str) -> None:
        self.capture(name, "titled-shot", wire_text(title))

    def close_system_dialog(self, title: str) -> None:
        windows("titled-close", wire_text(title))

    def refuse_listening(self) -> None:
        answer = windows("refuse-firewall").strip()
        if answer != "none":
            self.log(f"the firewall's question: {answer}")

    def window_shot(self, title: str, name: str) -> None:
        self.capture(name, "titled-capture", wire_text(title))

    def window(self) -> tuple[int, int]:
        """The shell's window's size in device pixels."""
        # The largest of the shell's windows is the browser window (an extension's popup is another).
        sizes = []
        for line in windows("windows").splitlines():
            parts = line.split()
            if len(parts) >= 5 and parts[1] == "Zed::Window" and "x" in parts[3] and parts[4] == "owner=0":
                width, height = parts[3].split("x")
                sizes.append((int(width) * int(height), int(width), int(height)))
        return max(sizes)[1:] if sizes else (1920, 1230)

    def take_keyboard(self) -> None:
        width, height = self.window()
        before = self.state()
        shown = before.get("shown")
        windows("click", str(int(width * 0.06)), str(int(height * 0.85)))
        self.rest(0.5)
        # Late in the run the rows reach this place: a click that chose another tab goes back to the one shown, whose
        # own row takes the keyboard for its title. A page that only changed its title keeps its address.
        after = self.state()
        if shown and after.get("shown") != shown and after.get("url") != before.get("url"):
            self.command(f"press-tab {shown}")
            self.rest(0.5)
            place = self.command(f"tab-anchor {shown}")
            if not place.startswith("error"):
                x, y, width, height, scale = (float(value) for value in place.split())
                self.click_point(x + width / 2, y + height / 2, scale)
                self.rest(0.5)

    def click_page(self, fx: float, fy: float) -> None:
        width, height = self.window()
        windows("click", str(int(width * fx)), str(int(height * fy)))

    def click_point(self, x: float, y: float, scale: float) -> None:
        windows("click", str(round(x * scale)), str(round(y * scale)))

    def drag_point(self, start: tuple[float, float], end: tuple[float, float], scale: float) -> None:
        (x1, y1), (x2, y2) = [(round(x * scale), round(y * scale)) for x, y in (start, end)]
        windows("drag", f"{x1},{y1}", f"{x2},{y2}")

    def right_click_page(self, fx: float, fy: float) -> None:
        width, height = self.window()
        windows("rclick", str(int(width * fx)), str(int(height * fy)))

    def right_click_point(self, x: float, y: float, scale: float) -> None:
        windows("rclick", str(round(x * scale)), str(round(y * scale)))

    def person_click(self, x: float, y: float, scale: float, button: str = "left") -> None:
        self.person_input("real-click", str(round(x * scale)), str(round(y * scale)), button)

    def person_move(self, x: float, y: float, scale: float) -> None:
        self.person_input("real-move", str(round(x * scale)), str(round(y * scale)))

    def person_move_page(self, fx: float, fy: float) -> None:
        width, height = self.window()
        self.person_input("real-move", str(int(width * fx)), str(int(height * fy)))

    def person_drag(self, start: tuple[float, float], end: tuple[float, float], scale: float) -> None:
        (x1, y1), (x2, y2) = [(round(x * scale), round(y * scale)) for x, y in (start, end)]
        self.person_input("real-drag", f"{x1},{y1}", f"{x2},{y2}")

    def closes_windows(self) -> bool:
        return True

    def draws_title_strip(self) -> bool:
        return True

    def frames_popups(self) -> bool:
        return True

    def popup_problems(self) -> list[str]:
        shown = [line.split() for line in windows("windows").splitlines()]
        shown = [parts for parts in shown if len(parts) >= 5 and parts[1] == "Zed::Window"]
        # The browser window is the largest of them.
        area = lambda parts: int(parts[3].split("x")[0]) * int(parts[3].split("x")[1])
        popups = sorted(shown, key=area)[:-1]
        if not popups:
            return ["no pop-up shows"]
        framed = []
        for parts in popups:
            style = re.search(r"style=([0-9a-fA-F]{8})", windows("window-info", parts[0]))
            if not style or int(style[1], 16) & 0x00C00000:  # WS_CAPTION
                framed.append(f"the pop-up of {parts[3]} has the system's frame ({style and style[1]})")
        return framed

    def person_close_window(self, title: str) -> None:
        self.person_input("real-close-titled", wire_text(title))

    def window_titled(self, title: str) -> bool:
        return windows("titled", wire_text(title)).startswith("shown")

    def window_origin(self) -> tuple[int, int]:
        # `window-info`: `left,top widthxheight …` of the browser window.
        left, top = windows("window-info").split()[0].split(",")
        return int(left), int(top)

    def hover_page(self, fx: float, fy: float) -> None:
        # The system's pointer: Chrome reports a link under it only for real moves (a posted one is not enough).
        width, height = self.window()
        answer = self.while_away("pointer", str(int(width * fx)), str(int(height * fy)))
        if answer != "pointed":
            raise RuntimeError(answer or "the system did not move the pointer")

    def control_tab(self) -> None:
        windows("key", KEYS["Tab"], "ctrl")

    def page_shortcut(self, fx: float, fy: float, name: str) -> None:
        # The system's pointer and keyboard: a page's web view (WebView2) takes input in its own process, which
        # posted messages miss. The shell's window stays in front until `release_front` (or the run's end): the
        # command bar's pop-up closes as the window leaves the front.
        key = key_press(name)
        width, height = self.window()
        answer = self.while_away("real-input", str(int(width * fx)), str(int(height * fy)), *key)
        if answer != "pressed":
            raise RuntimeError(answer or "the system did not deliver the shortcut")

    def release_front(self) -> None:
        answer = windows("front-restore").strip()
        if answer not in ("restored", "nothing to restore"):
            self.log(f"front-restore: {answer}")

    def wheel_delta(self, fx: float, fy: float, delta: int, sideways: bool = False) -> None:
        width, height = self.window()
        # The pointer arrives over the page first, as before a person's scrolling.
        windows("move", str(int(width * fx)), str(int(height * fy)))
        windows("wheel-delta", str(int(width * fx)), str(int(height * fy)), f"={delta}", "sideways" if sideways else "")

    def while_away(self, action: str, *arguments: str, timeout: int = 60) -> str:
        """An action that needs the laptop's input, once the person there (or the check's own last real input) has left
        it alone for two minutes and no app with administrator rights is in front, which would swallow the input."""
        freed = False
        for _ in range(40):
            answer = windows(action, *arguments, timeout=timeout).strip()
            if answer.startswith("the user is at the computer"):
                time.sleep(10)
            elif answer.startswith("an app with administrator rights is in front") and not freed:
                freed = True
                self.log(f"{action}: {answer}; {windows('free-front').strip()}")
            else:
                break
        return answer

    def person_input(self, action: str, *arguments: str) -> str:
        """An action with the system's pointer or keyboard, which waits for the person at the laptop to leave it alone
        for two minutes. The check's own input does not count, nor what the shell sent just now to bring a window
        of its own forward for the command before this one."""
        windows("adopt", "6")
        answer = self.while_away(action, *arguments, timeout=120)
        self.log(f"{action}: {answer}")
        if answer.startswith("the screen is locked"):
            raise RuntimeError("the screen is locked: the system's pointer and keyboard reach only the lock screen")
        # A refused click can leave the window in exactly the state the check expects.
        expected = {
            "real-click": ("clicked",), "real-close-titled": ("clicked",),
            "real-drag": ("dragged",), "real-move": ("moved",),
            "drag-in": ("dropped Copy", "dropped Link"), "ime-compose": ("composing",),
        }
        if action != "emoji" and answer not in expected[action]:
            raise RuntimeError(f"no confirmation of {action}")
        return answer

    def drag_in(self, fx: float, fy: float, text: str, link: str = "") -> None:
        width, height = self.window()
        self.person_input("drag-in", str(int(width * fx)), str(int(height * fy)), text, link)

    def has_korean_input(self) -> bool:
        return ssh(WIN, "Test-Path 'HKCU:\\Control Panel\\International\\User Profile\\ko'").strip() == "True"

    def ime_compose(self, fx: float, fy: float, keys: str) -> None:
        width, height = self.window()
        self.person_input("ime-compose", str(int(width * fx)), str(int(height * fy)), keys)

    def ime_inject(self, fx: float, fy: float, preedit: str, committed: str) -> None:
        """A composition handed to the Ladybird page window there through its host's test hook (no input method with
        one is installed on the laptop)."""
        width, height = self.window()
        encode = lambda text: base64.b64encode(text.encode()).decode() if text else "none"  # noqa: E731
        self.log(f"ime-inject: {windows('ime-inject', str(int(width * fx)), str(int(height * fy)), encode(preedit), encode(committed)).strip()}")
        self.rest(1)

    def pip_shot(self, name: str, problems: list[str]) -> list[str]:
        try:
            if problems:
                (self.report / f"{name}.png").unlink(missing_ok=True)
                return problems
            self.capture(name, "pip-shot", remote_name="pip")
        except (OSError, RuntimeError) as error:
            return problems + [f"PiP capture failed: {error}"]
        return []

    def emoji_panel(self, fx: float, fy: float) -> None:
        """Open the emoji panel at the field's caret and insert its first emoji."""
        width, height = self.window()
        self.capture("ime-emoji-panel-screen", "emoji", str(int(width * fx)), str(int(height * fy)), remote_name="emoji")
        self.rest(1)

    def ime_commit(self, key: str) -> None:
        self.log(f"ime-commit: {windows('ime-commit', KEYS[key]).strip()}")

    def type_text(self, text: str) -> None:
        # A space does not survive the hop into the desktop session's task: it goes as its key.
        for index, word in enumerate(text.split(" ")):
            if index:
                windows("key", KEYS["space"])
            if word:
                windows("text", word)

    def key(self, name: str) -> None:
        if "+" in name or name.startswith("F") and name[1:].isdigit():
            # Modifiers and a key: a letter's virtual key is its capital's code.
            windows("key", *key_press(name))
        elif len(name) == 1:
            # A letter is its character: a posted key press makes none, where a real one is translated into it.
            windows("text", name)
        else:
            windows("key", KEYS[name])

    def system_notification(self, title: str, image: bool = True) -> list[str]:
        # A toast of the app id in the notification center, under the app's name and icon (gpui-shell.md).
        toasts = windows("toasts", "OpenArc").splitlines()
        return [] if any(line.startswith(title + " | ") for line in toasts) else [f"no toast {title!r} in {toasts!r}"]

    def hidden_browser(self) -> list[str]:
        listing = [line.split("\t") for line in windows("all-windows").splitlines() if "\t" in line]
        problems = [f"a window of Chrome's shows: {row}" for row in listing
                    if row[1] == "visible" and not row[2].startswith("Zed::") and row[2] != "PseudoConsoleWindow"]
        # Chrome's browser window: a frame with the active tab's title, never shown.
        if not any(row[1] == "hidden" and row[2] == "Chrome_WidgetWin_1" and len(row) > 3 and row[3] for row in listing):
            problems.append(f"no hidden Chrome window among {listing!r}")
        return problems

    def sandbox(self) -> list[str]:
        processes = [line.split("\t") for line in windows("processes").splitlines() if "\t" in line]
        renderers = [row for row in processes if len(row) > 2 and "--type=renderer" in row[2]]
        if not renderers:
            return [f"no renderer among {[row[:2] for row in processes]!r}"]
        return [f"renderer {row[0]} runs without the sandbox" for row in processes
                if len(row) > 2 and "--no-sandbox" in row[2]]

    def upload_file(self) -> str:
        ssh(WSL, f"printf 'parity' > {MOUNT}/parity-upload.txt")
        return f"{FOLDER}\\parity-upload.txt"

    def printed_pdf(self) -> bool:
        return ssh(WSL, f"ls {MOUNT}/{DOWNLOADS} | grep -c ' [0-9]*\\.pdf$'", check=False).strip() not in ("", "0")

    def file_dialog(self) -> bool:
        """Whether the system's file dialog shows (a file input's, on Windows always the system's)."""
        return windows("file-dialog").strip().startswith("shown")

    def choose_file(self, path: str) -> None:
        windows("file-dialog-choose", path)

    def system_opened(self) -> list[str]:
        return ssh(WSL, f"cat {MOUNT}/{DATA}/system-open.log 2>/dev/null", check=False).splitlines()

    def downloaded(self, path: str) -> bool:
        local = MOUNT + path[len(FOLDER):].replace("\\", "/")
        return ssh(WSL, f"test -s '{local}' && echo yes", check=False).strip() == "yes"

    def chat_callback(self, target: str) -> None:
        # The build host shares the laptop's loopback, where the shell's sign-in listens.
        ssh(WSL, f"curl -s -o /dev/null --max-time 10 {shlex.quote('http://127.0.0.1:1455' + target)}", check=False)


def lost_backdrop_steps(driver: Windows):
    """Mica goes from the window without a word to the shell, as a program that restyles every window takes it. The
    windows behind would show through the sidebar, so the shell has to notice at its next frame. It asks for Mica again
    the first time. Taken once more it draws its solid color, which it tells by setting no backdrop (1) itself, and
    stays there."""
    def backdrop(wanted: str):
        def check(state: dict) -> list[str]:
            found = ""
            if not wait(lambda: backdrop_now(wanted), 5):
                found = windows("backdrop").strip()
            return [f"the backdrop is {found}, not {wanted}"] if found else []
        return check

    def backdrop_now(wanted: str) -> bool:
        return windows("backdrop").strip() == wanted

    def take() -> None:
        # Auto, which draws nothing behind the content either and is never the shell's own choice.
        if windows("backdrop", "0").strip() != "0":
            raise RuntimeError("could not take the backdrop")
        driver.command("action openarc::ToggleSidebar")
        driver.command("action openarc::ToggleSidebar")

    def redraw() -> None:
        driver.command("action openarc::NextSpace")
        driver.command("action openarc::PreviousSpace")

    return [
        # The window follows the system's appearance, so it stands on Mica.
        ("backdrop-mica", lambda: driver.command("appearance system"), backdrop("2")),
        ("backdrop-back", take, backdrop("2")),
        ("backdrop-solid", take, backdrop("1")),
        ("backdrop-stays-solid", redraw, backdrop("1")),
    ]


def portrait_steps(driver: Windows):
    """Exercise the native page's keyboard handoff and the GPUI controls over it without using the clipboard."""
    def card():
        dpi, *regions = driver.command("over-pages").split("; ")
        for region in regions:
            x, y, width, height, radius = map(float, region.split()[:5])
            # The marker covers the area inside the border. At 150% the 260×250 card reports
            # 258.67×248.67 because GPUI aligns the border to device pixels.
            if 257 <= width <= 260 and 247 <= height <= 250 and radius == 20:
                return x, y, float(dpi)
        return None

    def open_card():
        driver.take_keyboard()
        driver.key("ctrl+t")
        if not wait(lambda: driver.state().get("command_bar"), 4):
            raise RuntimeError("Ctrl+T did not open the command bar")
        if windows("text", wire_text("Capture in Portrait Mode")).strip() != "typed":
            raise RuntimeError("could not type the command")
        driver.key("Return")

    def shown(state):
        return [] if state.get("shown") == "Blue" and card() else ["no Portrait card on Blue"]

    def choose_black():
        if not (bounds := card()):
            raise RuntimeError("no Portrait slider")
        x, y, scale = bounds
        driver.click_point(x + 238, y + 195, scale)

    def black(state):
        from PIL import Image

        if not (bounds := card()):
            return ["Portrait card closed"]
        x, y, scale = bounds
        left, top = driver.picture_origin()
        # Inside the preview's top left, away from the page and the rounded edge.
        point = left + round((x + 24) * scale), top + round((y + 64) * scale)
        with Image.open(driver.capture("portrait-preview", "shot")) as frame:
            pixel = frame.convert("RGB").getpixel(point)
        return [] if max(pixel) < 32 else [f"black swatch left the backdrop at {pixel}"]

    def closed(state):
        return [] if state.get("shown") == "Blue" and not card() else ["Escape did not return to Blue"]

    return [
        ("portrait-page", lambda: driver.command("press-tab Blue"), dict(shown="Blue")),
        ("portrait-open", open_card, shown),
        ("portrait-black", choose_black, black),
        ("portrait-escape", lambda: driver.key("Escape"), closed),
    ]


def page_key_steps(driver: Windows):
    """The first Ctrl+, is the site's. The second opens Settings from the same native view."""
    url = f"http://{driver.local_site}/engine-comma.html"

    def open_fixture():
        driver.take_keyboard()
        driver.key("ctrl+t")
        if not wait(lambda: driver.state().get("command_bar"), 5):
            raise RuntimeError("Ctrl+T did not open the command bar")
        driver.type_text(url)
        driver.key("Return")

    def press():
        driver.click_page(0.63, 0.53)
        owner = windows("focused").split(" active=", 1)[0].strip()
        expected = "OpenArcLadybirdPage" if driver.engine == "ladybird" else "Chrome_WidgetWin_1"
        if not owner.endswith(" " + expected):
            raise RuntimeError(f"expected focus on {expected}, got {owner}")
        windows("key", "188", "ctrl")  # VK_OEM_COMMA

    def expect(title, settings):
        def check(state):
            problems = list(verify_engine(driver, state, driver.engine))
            if state.get("url") != url or state.get("shown") != title:
                problems.append(f"expected the fixture to report {title!r}")
            reply = windows("titled", "Accounts").strip()
            if settings and re.fullmatch(r"shown [1-9][0-9]*", reply):
                driver.window_shot("Accounts", "page-key-settings")
            elif settings or reply != "none":
                problems.append(f"expected Settings visible={settings}, got {reply!r}")
            return problems
        return check

    return [
        ("page-key-open", open_fixture, expect("Settings shortcut", False)),
        ("page-key-kept", press, expect("Kept Ctrl+,", False)),
        ("page-key-passed", press, expect("Passed Ctrl+,", True)),
        ("page-key-closed", lambda: driver.close_app_window("Accounts"), expect("Passed Ctrl+,", False)),
    ]


def split_key_steps(driver: Windows):
    """Win32 and the page report shifted digits and brackets differently. Exercise both input paths."""
    def prepare():
        if driver.command("press-tab Green") != "ok" or not wait(lambda: driver.state().get("shown") == "Green", 5):
            raise RuntimeError("could not select Green")
        if driver.command("open-in-split Blue") != "ok":
            raise RuntimeError("could not split Green with Blue")
        driver.rest(0.7)
        driver.click_page(0.68, 0.56)

    def focus(key, page_x=None):
        def press():
            if page_x is None:
                driver.take_keyboard()
            else:
                driver.click_page(page_x, 0.56)
            owner = windows("focused").split(" active=", 1)[0]
            expected = "Zed::Window" if page_x is None else "Chrome_WidgetWin_1"
            if not owner.strip().endswith(" " + expected):
                raise RuntimeError(f"expected focus on {expected}, got {owner}")
            if windows("key", str(key), "alt+shift").strip() != "pressed":
                raise RuntimeError("could not send split shortcut")
        return press

    def settings():
        driver.take_keyboard()
        if windows("key", "188", "ctrl").strip() != "pressed":  # VK_OEM_COMMA
            raise RuntimeError("could not send Ctrl+,")

    def settings_shown(state):
        reply = windows("titled", "Accounts").strip()
        return [] if reply.startswith("shown") else [f"Ctrl+, in the sidebar did not open Settings: {reply!r}"]

    return [
        ("split-prepared", prepare, dict(shown="Blue")),
        ("split-alt-shift-1", focus(ord("1")), dict(shown="Green")),
        ("split-alt-shift-2", focus(ord("2")), dict(shown="Blue")),
        ("split-alt-shift-prev", focus(0xDB), dict(shown="Green")),  # VK_OEM_4
        ("split-alt-shift-next", focus(0xDD), dict(shown="Blue")),   # VK_OEM_6
        ("split-alt-shift-1-page", focus(ord("1"), 0.68), dict(shown="Green")),
        ("split-alt-shift-2-page", focus(ord("2"), 0.34), dict(shown="Blue")),
        ("split-alt-shift-equals", focus(0xBB), dict(command_bar=True)),  # VK_OEM_PLUS
        ("split-alt-shift-equals-closed", lambda: driver.key("Escape"), dict(command_bar=False)),
        # A comma without Shift, pressed in the sidebar: on a Russian layout, the laptop's default, its key types a letter.
        ("sidebar-ctrl-comma", settings, settings_shown),
        ("sidebar-settings-closed", lambda: driver.close_app_window("Accounts"), dict(shown="Blue")),
    ]


if __name__ == "__main__":
    if show_slowest(Windows.report, sys.argv[1:]):
        sys.exit()
    Windows.side_panel = "side-panel" in sys.argv[1:]
    driver = Windows()
    # `--engine=webkit` runs the system's web view's steps on it (checks.webview_scenario).
    arguments = sys.argv[1:]
    driver.engine = next((argument.split("=", 1)[1] for argument in arguments if argument.startswith("--engine=")),
                         "chrome")
    selected = []
    if "--profile-extensions" in arguments:
        selected.extend(profile_extension_steps(driver, lambda: ssh(WSL, f'mkdir "{MOUNT}/{DATA}/Chrome/Profile 1"')))
    if "--portrait" in arguments:
        selected.extend(portrait_steps(driver))
    if "--lost-backdrop" in arguments:
        selected.extend(lost_backdrop_steps(driver))
    if "--page-keys" in arguments:
        selected.extend(page_key_steps(driver))
    if "--split-keys" in arguments:
        selected.extend(split_key_steps(driver))
    run(driver, choice(arguments),
        steps=(lambda _: selected) if selected else None)
