#!/usr/bin/env python3
"""Runtime smoke test for OpenArc's engine. Run through script/smoke_test.sh."""

from __future__ import annotations

import argparse
import ctypes
import datetime as dt
import fcntl
import glob
import http.server
import json
import os
import platform
import plistlib
import random
import re
import shutil
import signal
import socketserver
import sqlite3
import string
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# smoke_test.sh runs Python isolated (-I), which leaves this folder out of the module search.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from own_display import OwnDisplay

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "script" / "smoke_test" / "fixtures"
# The Chromium the repository pins (one line, e.g. 158.0.8127.108), which the Chrome engine builds.
CHROMIUM_VERSION_FILE = ROOT / "Chromium" / "VERSION"
SUPPORT = Path.home() / "Library" / "Application Support" / "OpenArc"
CRASH_DIRS = [Path.home() / "Library" / "Logs" / "DiagnosticReports"]
COPY_BUNDLE_ID = "com.levochkaa.OpenArc.smoketest"
COPY_NAME = "OpenArc Smoke"
COPY_DIR = Path.home() / "Library" / "Caches" / "OpenArcSmokeTest"
# Every run uses the same copy path, bundle id and defaults domain, so runs from other checkouts wait for this lock.
RUN_LOCK = COPY_DIR / "run.lock"
CHROME_ENGINE_FRAMEWORK = "OpenArc Framework.framework"
LADYBIRD_ENGINE_FRAMEWORK = "OpenArc Ladybird.framework"
# Every check runs on every engine. ENGINE_GAPS lists, per engine, the features it does not have; a check, or the part
# of one, that needs such a feature skips there with the reason, so a new check needs no entry here unless an engine
# lacks what it tests (docs/smoke-test.md).
ENGINE_GAPS = {
    "chrome": {},
    "webkit": {
        "chromium-extensions": "--load-extension loads a Chromium extension",
        "chromium-history": "WebKit pages write no Chromium History database",
        "screen-share-picker": "OpenArc's screen share picker",
        "notifications": "WKWebView gives apps no call for a site's notification permission; "
                         "Notification.requestPermission() answers denied",
        "translation": "translation is Chromium's",
        "built-in-blocker": "the built-in blocker filters Chromium's requests; WebKit uses the system's content "
                            "blockers",
        "cast": "Cast is Chromium's Media Router",
        "device-pickers": "WebKit gives pages no USB, serial, HID or Bluetooth devices",
    },
    "ladybird": {
        "chromium-extensions": "--load-extension loads a Chromium extension",
        "chromium-history": "Ladybird pages write no Chromium History database",
        "screen-share-picker": "Ladybird opens macOS's own picker, not OpenArc's",
        "translation": "translation is Chromium's",
        "built-in-blocker": "the built-in blocker filters Chromium's requests",
        "cast": "Cast is Chromium's Media Router",
        "device-pickers": "Ladybird gives pages no USB, serial, HID or Bluetooth devices",
    },
}
ENGINE_GAP_PREFIX = {"chrome": "not on the Chrome engine yet", "webkit": "not on WebKit", "ladybird": "not on Ladybird"}
# Utility services Chromium itself starts without a sandbox on macOS: video capture opens the cameras.
UNSANDBOXED_SERVICES = {"video_capture.mojom.VideoCaptureService"}
SYSTEM_TCC = Path("/Library/Application Support/com.apple.TCC/TCC.db")
LSREGISTER = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/"
              "lsregister")
USER_TCC = Path.home() / "Library" / "Application Support" / "com.apple.TCC" / "TCC.db"

HELP_EPILOG = f"""
What it does:
  Copies the app to {COPY_DIR}/OpenArcSmoke.app, gives it the bundle id
  {COPY_BUNDLE_ID} and the name "{COPY_NAME}", re-signs it with only
  get-task-allow, presets its defaults, and starts it through LaunchServices in
  the background on a virtual display of its own (script/own_display.py) with
  --no-activate, its own --runtime-suffix and agent socket,
  --use-mock-keychain and the test extension. Fixtures are served from
  127.0.0.1 on random ports. Checks run through the copy's own
  Contents/Resources/bin/openarc; window checks read and press the copy's
  windows in the background with cua-driver. By default (--engine chrome) the
  copy starts on the Chrome engine (OpenArc Framework.framework,
  docs/chrome-engine.md) with --openarc-engine=chrome, and the checks see that
  its pages run there. --engine webkit
  starts it on WebKit alone (docs/webkit-engine.md) and checks that no Chromium
  loads. --engine ladybird starts it on Ladybird (OpenArc Ladybird.framework,
  docs/ladybird-engine.md) and checks that its pages run in Ladybird's
  WebContent helpers and no Chromium loads. Every engine runs every check; one
  that needs a feature the engine lacks (ENGINE_GAPS) skips with the reason.
  --arch x86_64 starts a universal build's Intel slice (under Rosetta on
  Apple silicon), and the architecture check sees every process of the copy
  run as x86_64.
  Afterwards the copy is killed with
  SIGKILL, and its app copy, CEF- and Session- data and defaults are deleted.
  One run at a time: a run waits while another holds {RUN_LOCK} (--wait).

Checks:
  architecture, chromium-engine, sandbox, no-notification-request-at-launch, engine-version, page-load-js-navigation,
  webassembly, proprietary-codecs, agent-actions, extension-sees-tabs, passkeys, media-devices, history, history-title,
  adaptive-dark-mode, webkit-engine, page-accessibility, print-preview, cast-dialog, screen-share-picker, extension-popup,
  extension-side-panel, extension-dialogs, device-pickers, notification-after-site-permission, translate-in-place, background-launch,
  stability.

Set up once per Mac (docs/smoke-test.md):
  - Screen Recording for {COPY_BUNDLE_ID}: the picker asks macOS for screens and
    windows, and macOS prompts while the copy has no decision. Until someone
    allows or denies it once (--allow-system-prompts lets the check open the
    picker and the prompt), screen-share-picker skips.
  - Notifications for "{COPY_NAME}" in System Settings > Notifications: with
    them on, notification-after-site-permission also checks delivery.
  - no-notification-request-at-launch is conclusive only while macOS has no
    notification decision for the copy; --fresh-identity gives it a new bundle
    id for one run.

Needs the network: translate-in-place (Google's translation service).

Exit status: 0 when no check failed, 1 when any did, 2 when setup failed.
"""


# MARK: - Small helpers


def log(message: str) -> None:
    print(message, file=sys.stderr, flush=True)


def run(command: list[str], timeout: float = 60, check: bool = True, env: dict | None = None,
        input_text: str | None = None) -> subprocess.CompletedProcess:
    result = subprocess.run(command, capture_output=True, text=True, timeout=timeout, env=env, input=input_text)
    if check and result.returncode != 0:
        raise RuntimeError(f"{' '.join(command[:3])}… failed ({result.returncode}): {result.stderr.strip()[:400]}")
    return result


def random_token(length: int = 6) -> str:
    return "".join(random.choice(string.ascii_lowercase + string.digits) for _ in range(length))


def expected_chrome_major(app: Path | None = None) -> int | None:
    """The pinned Chromium's major version, else the one the app's Chrome engine framework names."""
    try:
        match = re.match(r"\s*(\d+)\.", CHROMIUM_VERSION_FILE.read_text())
        if match:
            return int(match.group(1))
    except OSError:
        pass
    versions = app / "Contents" / "Frameworks" / CHROME_ENGINE_FRAMEWORK / "Versions" if app else None
    if versions and versions.is_dir():
        for entry in sorted(versions.iterdir(), reverse=True):
            match = re.match(r"(\d+)\.", entry.name)
            if match:
                return int(match.group(1))
    return None


def pid_alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def relative_luminance(r: int, g: int, b: int) -> float:
    def channel(c: int) -> float:
        c = c / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def read_png(path: Path):
    """(width, height, pixel(x, y) → (r, g, b)) of an 8-bit RGB or RGBA PNG."""
    import zlib

    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError(f"{path} is not a PNG")
    offset, chunks, header = 8, [], None
    while offset < len(data):
        length = int.from_bytes(data[offset:offset + 4], "big")
        kind = data[offset + 4:offset + 8]
        body = data[offset + 8:offset + 8 + length]
        if kind == b"IHDR":
            header = body
        elif kind == b"IDAT":
            chunks.append(body)
        offset += 12 + length
    width, height = int.from_bytes(header[0:4], "big"), int.from_bytes(header[4:8], "big")
    depth, color, interlace = header[8], header[9], header[12]
    if depth != 8 or color not in (2, 6) or interlace:
        raise ValueError(f"{path}: unsupported PNG (depth {depth}, colour type {color}, interlace {interlace})")
    size = 4 if color == 6 else 3
    raw = zlib.decompress(b"".join(chunks))
    stride = width * size
    rows, previous = [], bytearray(stride)
    for y in range(height):
        kind = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            left = line[i - size] if i >= size else 0
            up = previous[i]
            corner = previous[i - size] if i >= size else 0
            if kind == 1:
                line[i] = (line[i] + left) & 255
            elif kind == 2:
                line[i] = (line[i] + up) & 255
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 255
            elif kind == 4:
                p = left + up - corner
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - corner)
                line[i] = (line[i] + (left if pa <= pb and pa <= pc else up if pb <= pc else corner)) & 255
        rows.append(line)
        previous = line

    def pixel(x: int, y: int) -> tuple[int, int, int]:
        row = rows[y]
        return row[x * size], row[x * size + 1], row[x * size + 2]

    return width, height, pixel


def wait_until(predicate, timeout: float, interval: float = 0.25):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        last = predicate()
        if last:
            return last
        time.sleep(interval)
    return last


class CheckFailed(Exception):
    def __init__(self, evidence: str, details: dict | None = None):
        super().__init__(evidence)
        self.evidence = evidence
        self.details = details or {}


class CheckSkipped(Exception):
    def __init__(self, reason: str, details: dict | None = None):
        super().__init__(reason)
        self.reason = reason
        self.details = details or {}


# MARK: - Agent environment

SESSION_VARIABLES = ("OPENARC_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_THREAD_ID", "T3CODE_THREAD_ID",
                     "CURSOR_TRACE_ID")


def agent_env(socket: str, session: str | None = None) -> dict:
    """The CLI's environment: this copy's socket, and no agent session unless a check asks for one, as an agent
    running the checks would otherwise lend its own."""
    env = {key: value for key, value in os.environ.items() if key not in SESSION_VARIABLES}
    env["OPENARC_AGENT_SOCKET"] = socket
    if session:
        env["OPENARC_SESSION"] = session
    return env


# MARK: - Fixture server


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_args) -> None:
        pass

    def end_headers(self) -> None:
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def do_POST(self) -> None:
        expected = b"test=confirm"
        if self.path != "/agent-submit" or self.headers.get("Content-Length") != str(len(expected)):
            self.send_error(400)
            return
        if self.rfile.read(len(expected)) != expected:
            self.send_error(400)
            return
        body = b"<h1>Submitted</h1>"
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:
        # `/slow?ms=N` answers after N ms, as a slow API does.
        if self.path.partition("?")[0] == "/slow":
            query = dict(part.split("=", 1) for part in self.path.partition("?")[2].split("&") if "=" in part)
            time.sleep(min(int(query.get("ms", "500")), 10000) / 1000)
            body = b'["Alpha", "Beta", "Gamma"]'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        # `/slow-download.bin` sends a first KB and no more for a minute, for a download still under way.
        if self.path == "/slow-download.bin":
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.end_headers()
            self.wfile.write(bytes(1024))
            self.wfile.flush()
            time.sleep(60)
            return
        # The page that asks for devices, the same one script/gpui_shell's checks open.
        if self.path in ("/devices.html", "/devices.js"):
            self.directory = str(ROOT / "script/gpui_shell/parity/pages")
        # `/slow.html` answers after 4 s, or `?s=` seconds, as a page that keeps loading.
        if self.path.startswith("/slow.html"):
            query = dict(part.split("=", 1) for part in self.path.partition("?")[2].split("&") if "=" in part)
            time.sleep(min(float(query.get("s", "4")), 10))
        try:
            super().do_GET()
        except BrokenPipeError:
            pass  # Stop, or another address, while the page still loaded.


class FixtureServer:
    def __init__(self, directory: Path):
        handler = lambda *args, **kwargs: QuietHandler(*args, directory=str(directory), **kwargs)  # noqa: E731
        self.server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), handler)
        self.server.daemon_threads = True
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def url(self, path: str) -> str:
        return f"http://127.0.0.1:{self.port}/{path}"

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()


# MARK: - cua-driver


class Cua:
    """Background window reads and presses through the cua-driver daemon."""

    def __init__(self, session: str):
        self.session = session
        self.path = shutil.which("cua-driver")

    @property
    def available(self) -> bool:
        return self.path is not None

    def call(self, tool: str, args: dict, timeout: float = 60) -> dict:
        if not self.path:
            raise CheckSkipped("cua-driver is not installed")
        payload = dict(args)
        payload.setdefault("session", self.session)
        result = run([self.path, "call", tool, json.dumps(payload)], timeout=timeout, check=False)
        text = result.stdout.strip()
        try:
            data = json.loads(text) if text else {}
        except json.JSONDecodeError:
            data = {"raw": text}
        if result.returncode != 0:
            raise RuntimeError(f"cua-driver {tool}: {(result.stderr or text).strip()[:400]}")
        return data

    def windows(self, pid: int) -> list[dict]:
        return self.call("list_windows", {"pid": pid}).get("windows", [])

    def state(self, pid: int, window_id: int, query: str | None = None, screenshot: Path | None = None,
              max_elements: int = 400) -> dict:
        args: dict = {"pid": pid, "window_id": window_id, "max_elements": max_elements, "timeout_ms": 5000}
        if query:
            args["query"] = query
        if screenshot:
            args["screenshot_out_file"] = str(screenshot)
        else:
            args["include_screenshot"] = False
        return self.call("get_window_state", args)

    def screenshot(self, pid: int, window_id: int, path: Path) -> Path | None:
        try:
            self.call("get_window_state", {
                "pid": pid, "window_id": window_id, "include_accessibility_tree": False,
                "screenshot_out_file": str(path),
            })
        except RuntimeError:
            return None
        return path if path.exists() else None

    def press(self, pid: int, window_id: int, token: str) -> dict:
        return self.call("click", {"pid": pid, "window_id": window_id, "element_token": token})

    def end(self) -> None:
        if self.path:
            run([self.path, "call", "end_session", json.dumps({"session": self.session})], check=False, timeout=20)


def tree_rows(state: dict) -> list[tuple[str, str]]:
    """(token, row text) for each row of a markdown tree."""
    snapshot = state.get("snapshot_id", "")
    rows = []
    for line in state.get("tree_markdown", "").splitlines():
        match = re.search(r"\[(\d+)\]", line)
        if match:
            rows.append((f"{snapshot}:{match.group(1)}", line.strip()))
    return rows


def find_row(state: dict, *patterns: str) -> tuple[str, str] | None:
    for token, text in tree_rows(state):
        if all(re.search(pattern, text, re.IGNORECASE) for pattern in patterns):
            return token, text
    return None


def read_app_role(pid: int) -> int:
    """Asks an app for its accessibility role, as VoiceOver does first; the AXError."""
    services = ctypes.CDLL("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices")
    foundation = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
    services.AXUIElementCreateApplication.restype = ctypes.c_void_p
    services.AXUIElementCopyAttributeValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
    foundation.CFStringCreateWithCString.restype = ctypes.c_void_p
    foundation.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
    foundation.CFRelease.argtypes = [ctypes.c_void_p]
    app = services.AXUIElementCreateApplication(pid)
    name = foundation.CFStringCreateWithCString(None, b"AXRole", 0x08000100)
    value = ctypes.c_void_p()
    error = services.AXUIElementCopyAttributeValue(app, name, ctypes.byref(value))
    for held in (value.value, name, app):
        if held:
            foundation.CFRelease(held)
    return error


# MARK: - One run at a time


class RunLock:
    """An exclusive lock on the copy's place; the kernel drops it when the run's process ends, even on SIGKILL."""

    def __init__(self, path: Path):
        self.path = path
        self.handle = None

    def acquire(self, timeout: float, owner: dict) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        handle = self.path.open("a+")
        deadline = time.monotonic() + timeout
        announced = False
        while True:
            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if not announced:
                    handle.seek(0)
                    log(f"Another smoke run holds {self.path} ({handle.read().strip() or 'no details'}); "
                        f"waiting up to {timeout / 60:g} min …")
                    announced = True
                if time.monotonic() > deadline:
                    handle.close()
                    raise TimeoutError(f"another smoke run still holds {self.path} after {timeout / 60:g} min")
                time.sleep(2)
        handle.seek(0)
        handle.truncate()
        handle.write(json.dumps(owner) + "\n")
        handle.flush()
        self.handle = handle


# MARK: - The isolated copy


def process_architecture(pid: int, native: str) -> str:
    """The architecture a process runs as: x86_64 when Rosetta translates it (kinfo_proc's P_TRANSLATED), else the
    host's."""
    libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib", use_errno=True)
    # CTL_KERN, KERN_PROC, KERN_PROC_PID; struct kinfo_proc is 648 bytes, kp_proc.p_flag an int at offset 32.
    mib = (ctypes.c_int * 4)(1, 14, 1, pid)
    info = ctypes.create_string_buffer(648)
    size = ctypes.c_size_t(len(info))
    if libc.sysctl(mib, 4, info, ctypes.byref(size), None, 0) != 0 or size.value < 36:
        return "unknown"
    flags = int.from_bytes(info.raw[32:36], "little")
    return "x86_64" if flags & 0x00020000 else native


class Instance:
    def __init__(self, source_app: Path, out_dir: Path, identity: str | None, extension: Path, engine: str,
                 arch: str = "native"):
        self.source_app = source_app
        self.engine = engine
        self.arch = arch
        self.out_dir = out_dir
        self.identity = identity
        self.extension = extension
        self.suffix = f"smoke-{random_token()}"
        # One fixed place: macOS's notification service ties the bundle id to the
        # app's path and refuses a client whose path moved since it last saw it.
        self.work_dir = COPY_DIR
        self.app = self.work_dir / "OpenArcSmoke.app"
        self.socket = f"/tmp/oa-smoke-{random_token(8)}.sock"
        self._pid: int | None = None
        self.display: OwnDisplay | None = None
        self.more_arguments: list[str] = []
        self.more_environment: dict[str, str] = {}
        self.cli_path = self.app / "Contents" / "Resources" / "bin" / "openarc"
        self.started_at = time.time()

    # Setup

    def prepare(self, site_engines: dict[str, str]) -> None:
        # A run that was stopped hard may have left its copy running.
        run(["/usr/bin/pkill", "-9", "-f", str(self.app)], check=False)
        shutil.rmtree(self.app, ignore_errors=True)
        self.work_dir.mkdir(parents=True, exist_ok=True)
        log(f"Copying {self.source_app} …")
        run(["/bin/cp", "-cR", str(self.source_app), str(self.app)], timeout=300)
        contents = self.app / "Contents"
        (contents / "embedded.provisionprofile").unlink(missing_ok=True)
        self._set_identity(contents / "Info.plist", COPY_BUNDLE_ID, COPY_NAME)
        original_id = self._read_plist(self.source_app / "Contents" / "Info.plist").get("CFBundleIdentifier", "")
        helpers = sorted((contents / "Frameworks").glob("*Helper*.app"))
        engine_helpers = sorted(self.engine_framework().glob("Versions/Current/Helpers/*.app"))
        for helper in [*helpers, *engine_helpers]:
            plist = helper / "Contents" / "Info.plist"
            helper_id = self._read_plist(plist).get("CFBundleIdentifier", "")
            if original_id and helper_id.startswith(original_id):
                # The alerts helper's name is what macOS's notification prompt shows.
                self._set_identity(plist, COPY_BUNDLE_ID + helper_id[len(original_id):], COPY_NAME)
        entitlements = self.work_dir / "entitlements.plist"
        entitlements.write_bytes(plistlib.dumps({"com.apple.security.get-task-allow": True}))
        identity = self.identity or "-"
        # The Chrome engine's helpers live in its framework, which seals them: helpers first, then the framework.
        engine_bundles = [*engine_helpers, self.engine_framework()] if engine_helpers else []
        for bundle in [*engine_bundles, *helpers, self.app]:
            run(["/usr/bin/codesign", "--force", "--sign", identity, "--entitlements", str(entitlements),
                 "--timestamp=none", str(bundle)], timeout=300)
        # Its windows, menus and panels open on a display no one looks at, never on the person's. It waits for another
        # run's copy to go: only then are the defaults of this bundle id free.
        self.display = OwnDisplay(self.app, log)
        self._reset_defaults()
        self._write_default("browser.settings.onboardingCompleted", "-bool", "YES")
        self._write_default("browser.settings.agentAccessEnabled", "-bool", "YES")
        # No consent prompt for the checks' own calls.
        self._write_default("browser.settings.agentAutoApprove", "-bool", "YES")
        self._write_default("SUEnableAutomaticChecks", "-bool", "NO")
        self._write_default("SUAutomaticallyUpdate", "-bool", "NO")
        # A copy that crashed while AppKit reopened its windows makes the next launch wait on macOS's modal
        # "unexpectedly quit while reopening windows" alert, which stalls the main run loop; with this AppKit skips
        # window restoration and that alert.
        self._write_default("ApplePersistenceIgnoreState", "-bool", "YES")
        # Downloads go to the report folder, never the person's Downloads folder.
        (self.out_dir / "downloads").mkdir(parents=True, exist_ok=True)
        self._write_default("browser.settings.downloadDirectoryPath", "-string", str(self.out_dir / "downloads"))
        if site_engines:
            args = []
            for site, engine in site_engines.items():
                args += [site, engine]
            self._write_default("browser.settings.siteEngines", "-dict", *args)

    def engine_framework(self) -> Path:
        return self.app / "Contents" / "Frameworks" / CHROME_ENGINE_FRAMEWORK

    @staticmethod
    def _read_plist(path: Path) -> dict:
        with path.open("rb") as handle:
            return plistlib.load(handle)

    @staticmethod
    def _set_identity(path: Path, bundle_id: str, name: str | None) -> None:
        run(["/usr/bin/plutil", "-replace", "CFBundleIdentifier", "-string", bundle_id, str(path)])
        if name:
            run(["/usr/bin/plutil", "-replace", "CFBundleDisplayName", "-string", name, str(path)])

    def _write_default(self, key: str, *value: str) -> None:
        run(["/usr/bin/defaults", "write", COPY_BUNDLE_ID, key, *value])

    def _reset_defaults(self) -> None:
        run(["/usr/bin/defaults", "delete", COPY_BUNDLE_ID], check=False)

    # Running

    def launch(self) -> None:
        log_path = self.out_dir / "app.log"
        arguments = [
            f"--runtime-suffix={self.suffix}",
            f"--agent-socket={self.socket}",
            "--no-activate",
            # For the whole process activating the app does nothing and its clipboard is its own (BrowserMain.mm):
            # the shell brings its Settings window and some panels forward on its own.
            "--parity-background",
            f"--openarc-engine={self.engine}",
            "--use-mock-keychain",
            f"--load-extension={self.extension}",
            # Older builds do not disable the bundle clone for test copies themselves.
            "--disable-features=MacAppCodeSignClone",
            *self.more_arguments,
        ]
        log(f"Starting the copy: {' '.join(arguments)}")
        self.started_at = time.time()
        # LaunchServices with -g starts the app in the background. Started directly,
        # macOS makes a new GUI process frontmost even though it never activates itself.
        # --arch x86_64 starts a universal build's Intel slice, under Rosetta on Apple silicon.
        arch = [] if self.arch == "native" else ["--arch", self.arch]
        override = os.environ.get("OPENARC_SYSTEM_VERSION")
        system_version = ["--env", f"OPENARC_SYSTEM_VERSION={override}"] if override else []
        # The shell's control file (`ui/window/control.rs`) runs what its menus run: a copy that never becomes the
        # active app has no enabled menu items to press.
        self.control_path.write_text("")
        self.control_path.with_suffix(".out").unlink(missing_ok=True)
        system_version += ["--env", f"OPENARC_SHELL_CONTROL={self.control_path}"]
        system_version += ["--env", f"OPENARC_PARITY_DISPLAY={self.display.display_id}"]
        for name, value in self.more_environment.items():
            system_version += ["--env", f"{name}={value}"]
        # `open` hands its environment on. An agent's own proxy must not reach the engine: Ladybird takes it for the
        # person's and keeps WebRTC off the network. Without a sync address the copy does not sync.
        environment = {key: value for key, value in os.environ.items()
                       if not key.lower().endswith("_proxy") and key != "OPENARC_SYNC_BASE_URL"}
        run(["/usr/bin/open", "-g", "-n", "-a", str(self.app), *arch, *system_version,
             "--stdout", str(log_path), "--stderr", str(log_path), "--args", *arguments], timeout=60, env=environment)
        executable = str(self.app / "Contents" / "MacOS" / "OpenArc")

        def main_pid():
            output = run(["/usr/bin/pgrep", "-f", f"^{re.escape(executable)}( |$)"], check=False).stdout.split()
            return int(output[0]) if output else None

        self._pid = wait_until(main_pid, 20, 0.2)
        if not self._pid:
            raise RuntimeError("the copy's main process did not start")

    @property
    def pid(self) -> int:
        return self._pid or -1

    @property
    def control_path(self) -> Path:
        return self.out_dir / "shell.control"

    def control(self, line: str, timeout: float = 10) -> str:
        """Sends the shell one control command, for its front window, and waits for the answer."""
        path = self.control_path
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
            time.sleep(0.1)
        return "error: no answer"

    def alive(self) -> bool:
        if not self._pid:
            return False
        try:
            os.kill(self._pid, 0)
        except ProcessLookupError:
            return False
        return run(["/bin/ps", "-o", "stat=", "-p", str(self._pid)], check=False).stdout.strip()[:1] not in ("Z", "")

    def cli(self, *args: str, timeout: float = 60, session: str | None = None) -> object:
        env = agent_env(self.socket, session)
        result = run([str(self.cli_path), "--json", *args], timeout=timeout, check=False, env=env)
        if result.returncode != 0:
            raise RuntimeError(f"openarc {args[0]}: {(result.stderr or result.stdout).strip()[:400]}")
        text = result.stdout.strip()
        try:
            return json.loads(text) if text else None
        except json.JSONDecodeError:
            return text

    def eval(self, script: str, tab: str | None = None, timeout: float = 60):
        args = ["eval", script] if tab is None else ["eval", "--tab", tab, script]
        result = self.cli(*args, timeout=timeout)
        return result.get("value") if isinstance(result, dict) else result

    def wait_ready(self, timeout: float = 90) -> dict:
        def ready():
            if not self.alive():
                raise RuntimeError("the copy exited; see app.log")
            if not os.path.exists(self.socket):
                return None
            try:
                status = self.cli("status", timeout=10)
            except RuntimeError:
                return None
            return status if isinstance(status, dict) and status.get("windows", 0) > 0 else None

        status = wait_until(ready, timeout, interval=0.5)
        if not status:
            raise RuntimeError(f"the agent socket did not answer within {timeout:.0f} s")
        return status

    def main_window(self, cua: Cua) -> dict | None:
        # On the Chrome engine a profile's hidden Chrome window (alpha 0, "OpenArc Engine Host") rides along with
        # OpenArc's window at the same frame.
        windows = [w for w in cua.windows(self.pid) if w.get("layer") == 0 and w["bounds"]["width"] > 400
                   and w.get("title") != "OpenArc Engine Host"]
        if not windows:
            return None
        area = lambda w: w["bounds"]["width"] * w["bounds"]["height"]  # noqa: E731
        largest = [w for w in windows if area(w) == max(area(w) for w in windows)]
        # Of windows the same size, OpenArc's own has its window controls (browser.window.control).
        if len(largest) == 1:
            return largest[0]

        def with_chrome():
            for window in largest:
                tree = cua.state(self.pid, window["window_id"], query="browser.window.control").get("tree_markdown", "")
                if "browser.window.control" in tree:
                    return window
            return None

        # Its accessibility tree may take a moment after launch; until then the caller asks again.
        return with_chrome()

    # Teardown

    def stop(self) -> None:
        # SIGTERM would show the quit alert; helpers outlive the main process for a moment.
        if self.alive():
            os.kill(self._pid, signal.SIGKILL)
        run(["/usr/bin/pkill", "-9", "-f", str(self.app)], check=False)
        stopped = wait_until(lambda: run(["/usr/bin/pgrep", "-f", str(self.app)], check=False).returncode == 1,
                             10, 0.3)
        # SIGKILL skips Chromium's cleanup. Only remove this smoke identity's clones once its helpers exit.
        if stopped:
            temp = run(["/usr/bin/getconf", "DARWIN_USER_TEMP_DIR"], check=False).stdout.strip()
            if Path(temp).is_absolute():
                shutil.rmtree(Path(temp).parent / "X" / f"{COPY_BUNDLE_ID}.code_sign_clone", ignore_errors=True)

    def clean(self) -> None:
        for name in (f"CEF-{self.suffix}", f"Session-{self.suffix}", f"Ladybird-{self.suffix}",
                     f"Userscripts-{self.suffix}", f"Plugins-{self.suffix}", f"Chat-{self.suffix}"):
            shutil.rmtree(SUPPORT / name, ignore_errors=True)
        shutil.rmtree(self.config_dir, ignore_errors=True)
        self._reset_defaults()
        run([LSREGISTER, "-u", str(self.app)], check=False)
        shutil.rmtree(self.app, ignore_errors=True)
        if self.display:
            self.display.close()
            self.display = None
        (self.work_dir / "entitlements.plist").unlink(missing_ok=True)
        Path(self.socket).unlink(missing_ok=True)

    @property
    def config_dir(self) -> Path:
        """The copy's config folder: themes, plugins and userscripts, apart from the person's."""
        return Path.home() / ".config" / f"openarc-{self.suffix}"

    def profile_dirs(self) -> list[Path]:
        root = SUPPORT / f"CEF-{self.suffix}"
        return [Path(p).parent for p in glob.glob(str(root / "**" / "History"), recursive=True)]


# MARK: - System state readers


def frontmost_pid() -> int | None:
    result = run(["/usr/bin/lsappinfo", "front"], check=False, timeout=5)
    asn = result.stdout.strip()
    if not asn:
        return None
    info = run(["/usr/bin/lsappinfo", "info", "-only", "pid", asn], check=False, timeout=5).stdout
    match = re.search(r"=\s*(\d+)", info)
    return int(match.group(1)) if match else None


class FocusWatch:
    """Polls the frontmost app while the copy runs."""

    def __init__(self, pid_provider):
        self.pid_provider = pid_provider
        self.samples = 0
        self.hits: list[float] = []
        self.stop_event = threading.Event()
        self.thread = threading.Thread(target=self._loop, daemon=True)

    def start(self) -> None:
        self.thread.start()

    def _loop(self) -> None:
        while not self.stop_event.is_set():
            front = frontmost_pid()
            self.samples += 1
            if front is not None and front == self.pid_provider():
                self.hits.append(time.time())
            self.stop_event.wait(0.5)

    def stop(self) -> None:
        self.stop_event.set()
        self.thread.join(timeout=5)


def tcc_state(service: str, client: str) -> str:
    """allowed, denied, not determined, or unknown when the databases can't be read."""
    readable = False
    for database in (SYSTEM_TCC, USER_TCC):
        try:
            connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True)
            rows = connection.execute(
                "SELECT auth_value FROM access WHERE service = ? AND client = ?", (service, client),
            ).fetchall()
            connection.close()
            readable = True
        except sqlite3.Error:
            continue
        if rows:
            return {0: "denied", 2: "allowed", 3: "limited"}.get(rows[0][0], f"auth_value {rows[0][0]}")
    return "not determined" if readable else "unknown"


class BannerWatch:
    """Watches macOS's notification banners and prompts for ones that name the copy.

    NotificationCenter draws every banner in one window that is on screen only while
    a banner shows; its accessibility tree holds the banner's text."""

    def __init__(self, cua: Cua, out_dir: Path):
        self.cua = cua
        self.out_dir = out_dir
        self.seen: list[dict] = []
        self.samples = 0
        self.errors: list[str] = []
        self.stop_event = threading.Event()
        self.thread = threading.Thread(target=self._loop, daemon=True)

    def start(self) -> None:
        if self.cua.available:
            self.thread.start()

    def stop(self) -> None:
        self.stop_event.set()
        if self.thread.is_alive():
            self.thread.join(timeout=10)

    def since(self, moment: float) -> list[dict]:
        return [banner for banner in self.seen if banner["time"] >= moment]

    def _loop(self) -> None:
        while not self.stop_event.is_set():
            try:
                self._sample()
            except Exception as error:  # noqa: BLE001 - keep watching
                self.errors.append(str(error)[:200])
            self.stop_event.wait(1)

    def _sample(self) -> None:
        self.samples += 1
        for pid in run(["/usr/bin/pgrep", "-x", "NotificationCenter"], check=False).stdout.split():
            for window in self.cua.windows(int(pid)):
                if not window.get("is_on_screen"):
                    continue
                state = self.cua.state(int(pid), window["window_id"], max_elements=300)
                rows = [text for _, text in tree_rows(state) if COPY_NAME in text]
                if not rows:
                    continue
                known = {row for banner in self.seen for row in banner["rows"]}
                if set(rows) <= known:
                    continue
                path = self.out_dir / f"notification-banner-{len(self.seen) + 1}.png"
                shot = self.cua.screenshot(int(pid), window["window_id"], path)
                self.seen.append({"time": time.time(), "rows": rows, "pid": int(pid),
                                  "window_id": window["window_id"], "screenshot": str(shot) if shot else None})



class LogWatch:
    """Streams the system log for notification permission requests by the copy.

    The process itself logs "Requesting authorization" whatever macOS already
    decided; usernoted logs "Sending request for permission" when it shows a prompt.
    Streaming catches messages that `log show` later no longer has."""

    MARKERS = ("Getting notification settings", "Requesting authorization", "Sending request for permission",
               "Authorization set for")
    PROMPTING = ("Requesting authorization", "Sending request for permission")

    def __init__(self, out_dir: Path):
        self.path = out_dir / "notification-log.txt"
        self.process: subprocess.Popen | None = None

    def start(self) -> None:
        predicate = (f'eventMessage CONTAINS "{COPY_BUNDLE_ID}" AND '
                     f'(subsystem == "com.apple.UserNotifications" OR process == "usernoted")')
        self.handle = self.path.open("w")
        self.process = subprocess.Popen(["/usr/bin/log", "stream", "--style", "ndjson", "--predicate", predicate],
                                        stdout=self.handle, stderr=subprocess.DEVNULL)
        time.sleep(1)

    def stop(self) -> None:
        if self.process and self.process.poll() is None:
            self.process.terminate()
            self.process.wait(timeout=10)
            self.handle.close()

    def requests(self, since: float = 0, until: float | None = None) -> list[dict]:
        """Permission requests and decisions as {time, process, message}."""
        found = []
        try:
            lines = self.path.read_text(errors="replace").splitlines()
        except OSError:
            return found
        for line in lines:
            try:
                entry = json.loads(line)
            except json.JSONDecodeError:
                continue
            message = entry.get("eventMessage", "")
            if not any(marker in message for marker in self.MARKERS):
                continue
            try:
                moment = dt.datetime.strptime(entry["timestamp"][:26], "%Y-%m-%d %H:%M:%S.%f").timestamp()
            except (KeyError, ValueError):
                moment = 0
            if moment < since or (until is not None and moment > until):
                continue
            process = Path(entry.get("processImagePath", "")).name
            found.append({"time": moment, "process": process, "message": message[:300]})
        return found


def new_crash_reports(since: float, app_path: Path) -> list[str]:
    # Any process of the copy counts, helpers too (a helper's report is named after the helper). An .ips report is
    # JSON with its slashes escaped, and macOS writes the home folder as /Users/USER with the folders below it
    # starred, so the bundle's name decides.
    found = []
    markers = (str(app_path), str(app_path.resolve()), f"/{app_path.name}/Contents/")
    for directory in CRASH_DIRS:
        for path in directory.glob("*"):
            try:
                if path.stat().st_mtime < since:
                    continue
                text = path.read_text(errors="replace")[:20000].replace("\\/", "/")
            except OSError:
                continue
            if not any(marker in text for marker in markers):
                continue
            # macOS may finish writing a previous run's report after the next
            # copy starts. Keep the mtime fallback for unrecognised formats.
            capture = re.search(r'^\s*"captureTime"\s*:\s*"([^"]+)"', text, re.MULTILINE)
            if capture:
                try:
                    if dt.datetime.strptime(capture[1], "%Y-%m-%d %H:%M:%S.%f %z").timestamp() < since:
                        continue
                except ValueError:
                    pass
            found.append(str(path))
    return found


# MARK: - The run


class SmokeTest:
    def __init__(self, options: argparse.Namespace):
        self.options = options
        self.out_dir = options.out
        self.out_dir.mkdir(parents=True, exist_ok=True)
        self.results: list[dict] = []
        self.cua = Cua(session=f"oa-smoke-{random_token()}")
        self.server = FixtureServer(FIXTURES)
        self.webkit_server = FixtureServer(FIXTURES)
        self.instance = Instance(options.app, self.out_dir, options.identity, FIXTURES / "extension", options.engine,
                                 options.arch)
        self.tabs: dict[str, str] = {}
        self.focus = FocusWatch(lambda: self.instance.pid)
        self.banners = BannerWatch(self.cua, self.out_dir)
        self.system_log = LogWatch(self.out_dir)
        self.window: dict | None = None
        self.facts: dict = {}
        self.waited_for_ladybird = False

    # Recording

    def lacks(self, *features: str) -> str | None:
        """Why the engine under test cannot run something that needs `features`, or None when it has them all."""
        gaps = ENGINE_GAPS.get(self.options.engine, {})
        missing = [gaps[feature] for feature in features if feature in gaps]
        return f"{ENGINE_GAP_PREFIX[self.options.engine]}: {'; '.join(missing)}" if missing else None

    def check(self, name: str, function, needs: tuple[str, ...] = ()) -> None:
        if self.options.only and name not in self.options.only:
            return
        if reason := self.lacks(*needs):
            log(f"• {name}: SKIP, {reason}")
            self.results.append({"name": name, "status": "skip", "evidence": reason, "details": {}})
            return
        log(f"• {name} …")
        started = time.monotonic()
        entry: dict = {"name": name, "_wall": (time.time(), None)}
        try:
            outcome = function() or {}
            entry["status"] = outcome.pop("status", "pass")
            entry["evidence"] = outcome.pop("evidence", "")
            entry["details"] = outcome
        except CheckSkipped as skip:
            entry.update(status="skip", evidence=skip.reason, details=skip.details)
        except CheckFailed as failure:
            entry.update(status="fail", evidence=failure.evidence, details=failure.details)
        except Exception as error:  # noqa: BLE001 - a broken check is a failed check
            entry.update(status="fail", evidence=f"{type(error).__name__}: {error}", details={})
        entry["seconds"] = round(time.monotonic() - started, 1)
        entry["_wall"] = (entry["_wall"][0], time.time())
        self.results.append(entry)
        log(f"  {entry['status'].upper()}: {entry['evidence']}")

    def shot(self, name: str, window_id: int | None = None) -> str | None:
        """A picture of one of the copy's windows, taken without bringing it forward."""
        window_id = window_id or (self.window or {}).get("window_id")
        if not window_id:
            return None
        path = self.out_dir / f"{name}.png"
        run(["/usr/sbin/screencapture", "-x", "-o", "-l", str(window_id), str(path)], check=False, timeout=30)
        if not path.exists() and self.cua.available:
            self.cua.screenshot(self.instance.pid, window_id, path)
        return str(path) if path.exists() else None

    def copy_windows(self) -> dict[int, dict]:
        return {w["window_id"]: w for w in self.cua.windows(self.instance.pid)}

    def wait_new_window(self, before: set[int], timeout: float = 10) -> dict | None:
        def found():
            fresh = [w for wid, w in self.copy_windows().items() if wid not in before and w.get("is_on_screen")]
            return fresh[0] if fresh else None

        return wait_until(found, timeout, 0.5)

    def page_value(self, tab: str, key: str, timeout: float = 15, done=lambda v: v not in (None, "pending")):
        """window.smoke[key] on the permissions fixture, once it settles."""
        script = f"JSON.stringify((window.smoke || {{}})[{json.dumps(key)}] ?? null)"
        return wait_until(lambda: (lambda v: v if done(v) else None)(json.loads(self.instance.eval(script, tab))),
                          timeout, 0.5)

    def open_tab(self, key: str, url: str) -> str:
        result = self.instance.cli("open", url, timeout=60)
        tab = result["tab"]
        self.tabs[key] = tab
        return tab

    def start_tab(self) -> str:
        """The fixture's start page, which the launch check opens; --only can leave that check out."""
        if "start" not in self.tabs:
            self.open_tab("start", self.server.url("index.html"))
        return self.tabs["start"]

    def select(self, tab: str) -> None:
        self.instance.cli("select", tab)
        time.sleep(0.5)

    # Flow

    def run(self) -> int:
        major = None if self.options.engine in ("webkit", "ladybird") else (self.options.expect_chrome_major
                                                              or expected_chrome_major(self.options.app))
        self.facts.update(app=str(self.options.app), engine=self.options.engine, expected_chrome_major=major,
                          bundle_id=COPY_BUNDLE_ID, system_version_override=os.environ.get("OPENARC_SYSTEM_VERSION"),
                          fixture_port=self.server.port, webkit_port=self.webkit_server.port,
                          started=dt.datetime.now().isoformat(timespec="seconds"))
        screen_capture_before = tcc_state("kTCCServiceScreenCapture", COPY_BUNDLE_ID)
        self.facts.update(screen_recording_state=screen_capture_before)
        try:
            webkit_site = f"http://127.0.0.1:{self.webkit_server.port}"
            self.instance.prepare({webkit_site: "webkit"})
            self.banners.start()
            self.system_log.start()
            self.focus.start()
            self.instance.launch()
            status = self.instance.wait_ready()
            self.facts["launch_seconds"] = round(time.time() - self.instance.started_at, 1)
            self.facts["initial_status"] = status
            if self.cua.available:
                self.window = wait_until(lambda: self.instance.main_window(self.cua), 30, 0.5)
        except Exception as error:  # noqa: BLE001
            log(f"Setup failed: {error}")
            self.results.append({"name": "setup", "status": "fail", "evidence": str(error), "details": {}})
            self.finish()
            return 2

        self.check("architecture", self.check_architecture)
        self.check("chromium-engine", self.check_chromium_engine)
        self.check("sandbox", self.check_sandbox)
        self.check("no-notification-request-at-launch", self.check_notifications_at_launch)
        self.check("engine-version", lambda: self.check_engine(major))
        self.check("page-load-js-navigation", self.check_navigation)
        self.check("webassembly", self.check_webassembly)
        self.check("proprietary-codecs", self.check_codecs)
        self.check("agent-actions", self.check_agent_actions)
        self.check("agent-changes", self.check_agent_changes)
        self.check("agent-sessions", self.check_agent_sessions)
        self.check("agent-read", self.check_agent_read)
        self.check("extension-sees-tabs", self.check_extension_tabs, needs=("chromium-extensions", "extension-tab-list"))
        self.check("passkeys", self.check_passkeys, needs=("webauthn",))
        self.check("media-devices", self.check_media_devices)
        self.check("history", self.check_history)
        self.check("history-title", self.check_history_title)
        self.check("adaptive-dark-mode", self.check_adaptive_dark_mode)
        self.check("built-in-blocker", self.check_content_blocking, needs=("built-in-blocker",))
        self.check("webkit-engine", self.check_webkit)
        self.check("userscripts", self.check_userscripts, needs=("userscripts",))
        gui_checks = [
            ("page-accessibility", self.check_page_accessibility, ()),
            ("find-in-page", self.check_find, ()),
            ("print-preview", self.check_print_preview, ()),
            ("cast-dialog", self.check_cast, ("cast",)),
            ("screen-share-picker", lambda: self.check_screen_share(screen_capture_before),
             ("screen-share-picker",)),
            ("extension-popup", self.check_extension_popup, ("chromium-extensions", "extension-toolbar")),
            ("extension-side-panel", self.check_extension_side_panel, ("chromium-extensions", "extension-toolbar")),
            ("extension-dialogs", self.check_extension_dialogs, ("chromium-extensions",)),
            ("device-pickers", self.check_device_pickers, ("device-pickers",)),
            ("notification-after-site-permission", self.check_notification_permission,
             ("notifications", "site-permission-prompts")),
            # Last: pressing a button in the copy (the plugin's consent panel) gives it a key window, and a print
            # preview after that brings the copy forward, which background-launch counts.
            ("theme", self.check_theme, ()),
            ("plugins", self.check_plugins, ()),
        ]
        for name, function, needs in gui_checks:
            if self.options.only and name not in self.options.only:
                continue
            if self.options.no_gui:
                self.results.append({"name": name, "status": "skip", "evidence": "--no-gui", "details": {}})
            else:
                self.check(name, function, needs=needs)
        self.check("translate-in-place", self.check_translate, needs=("translation",))
        self.qualify_launch_notification_check()
        self.check("background-launch", self.check_background)
        self.check("stability", self.check_stability)
        return self.finish()

    def finish(self) -> int:
        self.focus.stop()
        self.banners.stop()
        self.system_log.stop()
        if self.options.keep:
            log(f"--keep: the copy keeps running (pid {self.instance.pid}, socket {self.instance.socket}).")
        else:
            self.instance.stop()
            self.instance.clean()
            subprocess.run([sys.executable, str(ROOT / "script/cleanup_test_webkit.py"),
                            "--apply", "--finished", COPY_BUNDLE_ID], check=False, stdout=sys.stderr)
        self.cua.end()
        self.server.close()
        self.webkit_server.close()
        failed = [r for r in self.results if r["status"] == "fail"]
        summary = {
            "ok": not failed,
            "facts": self.facts,
            "counts": {s: sum(r["status"] == s for r in self.results) for s in ("pass", "warn", "fail", "skip")},
            "checks": self.results,
            "report_dir": str(self.out_dir),
        }
        (self.out_dir / "report.json").write_text(json.dumps(summary, indent=2, default=str))
        self.print_report(summary)
        if any(r["name"] == "setup" for r in failed):
            return 2
        return 1 if failed else 0

    def print_report(self, summary: dict) -> None:
        marks = {"pass": "PASS", "warn": "WARN", "fail": "FAIL", "skip": "SKIP"}
        print(f"OpenArc engine smoke test: {self.options.app}")
        print(f"Engine {self.options.engine}, expected Chromium {self.facts.get('expected_chrome_major')}, "
              f"copy {COPY_BUNDLE_ID}, "
              f"report {self.out_dir}")
        print()
        for result in self.results:
            print(f"[{marks.get(result['status'], result['status'])}] {result['name']} ({result.get('seconds', 0)} s)")
            print(f"       {result['evidence']}")
            for shot in result.get("details", {}).get("screenshots", []) or []:
                print(f"       screenshot: {shot}")
        counts = summary["counts"]
        print()
        print(f"{counts['pass']} passed, {counts['warn']} passed with notes, {counts['fail']} failed, "
              f"{counts['skip']} skipped")
        print()
        print("JSON summary:")
        print(json.dumps({"ok": summary["ok"], "counts": counts, "report": str(self.out_dir / "report.json"),
                          "checks": {r["name"]: r["status"] for r in self.results}}, indent=2))

    # MARK: Checks

    def check_notifications_at_launch(self) -> dict:
        tab = self.start_tab()
        permission = self.instance.eval(
            "typeof Notification === 'function' && Notification.permission ? Notification.permission"
            " : 'unsupported'", tab)
        query = self.instance.eval(
            "navigator.permissions ? navigator.permissions.query({name: 'notifications'}).then(s => s.state)"
            " : 'unsupported'", tab)
        # The prompt came about four seconds after launch when the engine asked at startup.
        remaining = self.instance.started_at + 10 - time.time()
        if remaining > 0:
            time.sleep(remaining)
        banners = self.banners.since(self.instance.started_at)
        requests = [r for r in self.system_log.requests(since=self.instance.started_at - 1)
                    if any(marker in r["message"] for marker in LogWatch.PROMPTING)]
        details = {"permission": permission, "permissions_query": query, "banners": banners,
                   "system_log_requests": requests,
                   "banner_samples": self.banners.samples, "banner_errors": self.banners.errors[:3],
                   "screenshots": [b["screenshot"] for b in banners if b["screenshot"]],
                   "method": f"Notification.permission and permissions.query in a page; the system log streamed "
                             f"from before launch for 'Requesting authorization' (logged by the asking process "
                             f"whatever macOS decided before) and usernoted's 'Sending request for permission' "
                             f"for {COPY_BUNDLE_ID} and its helpers; for the first 10 s, macOS's NotificationCenter "
                             f"window is read every second (cua-driver) for prompts naming {COPY_NAME!r}"}
        problems = []
        # WKWebView can deny notifications without prompting. Older Ladybird builds lacked both APIs.
        engine = self.options.engine
        if not (permission == "default" or (engine == "webkit" and permission == "denied")
                or (engine == "ladybird" and permission == "unsupported")):
            problems.append(f"Notification.permission is {permission!r}")
        if query != "prompt" and not (engine == "ladybird" and query == "unsupported"):
            problems.append(f"permissions.query is {query!r}")
        if requests:
            problems.append(f"the copy asked macOS for notification permission at launch: "
                            f"{requests[0]['process']}: {requests[0]['message'][:160]}")
        if banners:
            problems.append("macOS showed a notification prompt for the copy at launch: "
                            + " | ".join(banners[0]["rows"])[:300])
        if problems:
            raise CheckFailed("; ".join(problems), details)
        watched = (f"no macOS prompt naming {COPY_NAME!r} in {self.banners.samples} reads of NotificationCenter"
                   if self.banners.samples else "macOS banners not watched (no cua-driver)")
        return {"evidence": f"Notification.permission={permission}, permissions.query={query}; no permission "
                            f"request from the copy in the system log during the first 10 s; {watched}",
                **details}

    def check_architecture(self) -> dict:
        """The copy and every process it started run as --arch asks: x86_64 under Rosetta on Apple silicon."""
        if self.options.engine == "ladybird" and not self.ladybird_renderers():
            raise CheckFailed("no WebContent process from the Ladybird framework")
        app = str(self.instance.app) + "/"
        native = platform.machine()
        wanted = native if self.options.arch == "native" else self.options.arch
        processes, wrong = {}, []
        for line in run(["/bin/ps", "-axww", "-o", "pid=,command="], check=False).stdout.splitlines():
            pid, _, command = line.strip().partition(" ")
            if not command.startswith(app):
                continue
            arch = process_architecture(int(pid), native)
            name = command[len(app):].split(" --", 1)[0]
            processes.setdefault(f"{name} ({arch})", 0)
            processes[f"{name} ({arch})"] += 1
            if arch != wanted:
                wrong.append(f"{pid} {name}: {arch}")
        details = {"wanted": wanted, "host": native, "processes": processes,
                   "method": "kinfo_proc P_TRANSLATED of every process running from the copy"}
        if not processes:
            raise CheckFailed("no process runs from the copy", details)
        if wrong:
            raise CheckFailed(f"{len(wrong)} processes do not run as {wanted}: {'; '.join(wrong[:5])}", details)
        return {"evidence": f"{sum(processes.values())} processes run as {wanted}", **details}

    def check_chromium_engine(self) -> dict:
        """Pages run where --engine says: renderers from the Chrome engine's framework, WebKit, or Ladybird."""
        frameworks = self.instance.app / "Contents" / "Frameworks"
        if self.options.engine == "webkit":
            self.start_tab()
            return self.check_no_chromium(frameworks)
        if self.options.engine == "ladybird":
            return self.check_ladybird_processes(frameworks)
        engine_helpers = str(self.instance.engine_framework()) + "/"

        def renderers():
            lines = run(["/usr/bin/pgrep", "-fl", "--", "--type=renderer"], check=False).stdout.splitlines()
            ours = [line for line in lines if str(frameworks) in line]
            return ours or None

        found = wait_until(renderers, 20, 0.5) or []
        on_chrome = [line for line in found if engine_helpers in line]
        details = {"renderers": found, "method": "renderer processes of the copy by executable path"}
        if not self.instance.engine_framework().exists():
            raise CheckFailed(f"the app has no {CHROME_ENGINE_FRAMEWORK}", details)
        if not on_chrome or len(on_chrome) != len(found):
            raise CheckFailed(f"{len(on_chrome)} of {len(found)} renderers run from the Chrome engine's "
                              "framework", details)
        return {"evidence": f"{len(found)} renderers run from {CHROME_ENGINE_FRAMEWORK}", **details}

    def check_sandbox(self) -> dict:
        """Chromium's processes run inside the macOS sandbox, so a page that breaks the engine stays locked in."""
        frameworks = str(self.instance.app / "Contents" / "Frameworks") + "/"
        sandbox_check = ctypes.CDLL("/usr/lib/libSystem.B.dylib").sandbox_check
        sandbox_check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
        sandbox_check.restype = ctypes.c_int
        if self.options.engine == "ladybird":
            return self.check_ladybird_sandbox(sandbox_check)
        if self.options.engine == "webkit":
            return self.check_webkit_sandbox(sandbox_check)
        processes, unsandboxed = [], []
        for line in run(["/bin/ps", "-axww", "-o", "pid=,command="], check=False).stdout.splitlines():
            pid, _, command = line.strip().partition(" ")
            kind = re.search(r"--type=([a-z-]+)", command)
            if frameworks not in command or not kind or kind.group(1) not in ("renderer", "gpu-process", "utility"):
                continue
            service = re.search(r"--utility-sub-type=(\S+)", command)
            name = kind.group(1) + (f" {service.group(1)}" if service else "")
            if service and service.group(1) in UNSANDBOXED_SERVICES:
                continue
            processes.append(name)
            if "--no-sandbox" in command or sandbox_check(int(pid), None, 0) != 1:
                unsandboxed.append(f"{pid} {name}")
        details = {"processes": sorted(processes), "unsandboxed": unsandboxed,
                   "skipped_services": sorted(UNSANDBOXED_SERVICES),
                   "method": "sandbox_check() on every renderer, GPU and utility process of the copy, and no "
                             "--no-sandbox on their command lines"}
        if not any(name == "renderer" for name in processes):
            raise CheckFailed("no renderer process of the copy was found", details)
        if unsandboxed:
            raise CheckFailed(f"{len(unsandboxed)} of {len(processes)} processes run without the sandbox", details)
        return {"evidence": f"all {len(processes)} renderer, GPU and utility processes run in the sandbox", **details}

    def check_webkit_sandbox(self, sandbox_check) -> dict:
        """WebKit's page, network and GPU processes for the copy run in the sandbox macOS starts them in."""
        responsible = ctypes.CDLL("/usr/lib/libSystem.B.dylib").responsibility_get_pid_responsible_for_pid
        responsible.argtypes = [ctypes.c_int]
        responsible.restype = ctypes.c_int
        # WebKit starts its page process with the first page, and the shell starts on the command bar, with none.
        self.start_tab()

        def read() -> tuple[list[str], list[str]]:
            processes, unsandboxed = [], []
            for line in run(["/bin/ps", "-axww", "-o", "pid=,comm="], check=False).stdout.splitlines():
                pid, _, command = line.strip().partition(" ")
                name = command.rsplit("/", 1)[-1]
                if not name.startswith("com.apple.WebKit.") or responsible(int(pid)) != self.instance.pid:
                    continue
                processes.append(name.removeprefix("com.apple.WebKit."))
                if sandbox_check(int(pid), None, 0) != 1:
                    unsandboxed.append(f"{pid} {name}")
            return processes, unsandboxed

        wait_until(lambda: "WebContent" in read()[0], 15, 0.5)
        processes, unsandboxed = read()
        details = {"processes": sorted(processes), "unsandboxed": unsandboxed,
                   "method": "sandbox_check() on every com.apple.WebKit.* process macOS counts as the copy's "
                             "(responsibility_get_pid_responsible_for_pid)"}
        if "WebContent" not in processes:
            raise CheckFailed("no WebKit WebContent process of the copy was found", details)
        if unsandboxed:
            raise CheckFailed(f"{len(unsandboxed)} of {len(processes)} WebKit processes run without the sandbox",
                              details)
        return {"evidence": f"all {len(processes)} WebKit processes run in the sandbox: "
                            f"{', '.join(sorted(set(processes)))}", **details}

    def mapped_engines(self) -> list[str]:
        # macOS can keep a framework's version directory open after checking which engines are available.
        # Only text mappings belong to the process image. -a intersects the descriptor and PID filters.
        mapped = run(["/usr/sbin/lsof", "-a", "-p", str(self.instance.pid), "-d", "txt", "-Fn"], timeout=30).stdout
        return sorted(name for name in ("Chromium Embedded Framework", "OpenArc Framework", "OpenArc Ladybird")
                      if f"/{name}.framework/" in mapped)

    def check_no_chromium(self, frameworks: Path) -> dict:
        """On WebKit, no Chromium loads: no helper process from the bundle and neither framework in the app."""
        time.sleep(2)
        helpers = [line for line in run(["/usr/bin/pgrep", "-fl", "--", str(frameworks)], check=False)
                   .stdout.splitlines() if line.strip()]
        loaded = self.mapped_engines()
        details = {"helper_processes": helpers, "loaded_frameworks": loaded,
                   "method": "processes started from the copy's Contents/Frameworks, and the main process's "
                             "text mappings (lsof -d txt) for engine frameworks"}
        if helpers or loaded:
            raise CheckFailed(f"Chromium runs on WebKit: {len(helpers)} helper process(es), frameworks loaded: "
                              f"{loaded or 'none'}", details)
        return {"evidence": "no helper process from the bundle; the Chrome engine is not loaded",
                **details}

    def ladybird_renderers(self) -> list[str]:
        """Wait once for this copy's first WebContent, then take a fresh snapshot for each check."""
        framework = self.instance.app / "Contents" / "Frameworks" / LADYBIRD_ENGINE_FRAMEWORK
        executable = re.compile(rf"^\d+\s+{re.escape(str(framework))}/(?:Versions/[^/]+/)?Helpers/ladybird-render(?: |$)")

        def web_content():
            lines = run(["/usr/bin/pgrep", "-fl", "--", "ladybird-render"], check=False).stdout.splitlines()
            return [line for line in lines if executable.match(line.strip())]

        if self.waited_for_ladybird:
            return web_content()
        # A fresh session may have no web page until the first navigation.
        self.start_tab()
        self.waited_for_ladybird = True
        # A cold Rosetta translation can take longer than the agent socket and window to become ready.
        timeout = 60 if self.options.arch == "x86_64" and platform.machine() == "arm64" else 20
        return wait_until(web_content, timeout, 0.5) or []

    def check_ladybird_processes(self, frameworks: Path) -> dict:
        """On Ladybird, pages run in WebContent helpers (ladybird-render) from Ladybird's framework, and no Chromium
        loads."""
        found = self.ladybird_renderers()
        chromium = [line for line in run(["/usr/bin/pgrep", "-fl", "--", "--type=renderer"], check=False)
                    .stdout.splitlines() if str(frameworks) in line]
        loaded = self.mapped_engines()
        details = {"web_content": found, "chromium_renderers": chromium, "loaded_frameworks": loaded,
                   "method": "WebContent processes started from the copy's Ladybird framework, Chromium renderers "
                             "from the bundle, and the main process's text mappings (lsof -d txt)"}
        if not found:
            raise CheckFailed("no WebContent process from the Ladybird framework", details)
        if chromium or loaded != ["OpenArc Ladybird"]:
            raise CheckFailed(f"Chromium runs on Ladybird: {len(chromium)} renderer(s), frameworks loaded: {loaded}",
                              details)
        return {"evidence": f"{len(found)} WebContent process(es) from {LADYBIRD_ENGINE_FRAMEWORK}; no Chromium "
                            "renderer, and only Ladybird's framework is loaded", **details}

    def check_ladybird_sandbox(self, sandbox_check) -> dict:
        """Ladybird's helpers that handle pages, images, requests and drawing run inside the macOS sandbox."""
        if not self.ladybird_renderers():
            raise CheckFailed("no WebContent process from the Ladybird framework")
        helpers = str(self.instance.app / "Contents" / "Frameworks" / LADYBIRD_ENGINE_FRAMEWORK) + "/"
        # The helpers' executables: WebContent, ImageDecoder, RequestServer, Compositor, MediaServer, AudioServer,
        # VideoDecoderServer, WebRTCClient and CameraServer.
        sandboxed_kinds = ("ladybird-render", "ladybird-image", "ladybird-net", "ladybird-gpu", "ladybird-media",
                           "ladybird-audio", "ladybird-video", "ladybird-webrtc", "ladybird-camera", "ladybird-screen")
        processes, unsandboxed = [], []
        for line in run(["/bin/ps", "-axww", "-o", "pid=,command="], check=False).stdout.splitlines():
            pid, _, command = line.strip().partition(" ")
            if helpers not in command:
                continue
            name = command.split("/Helpers/", 1)[-1].split(" ", 1)[0]
            if name not in sandboxed_kinds:
                continue
            processes.append(name)
            if sandbox_check(int(pid), None, 0) != 1:
                unsandboxed.append((int(pid), name))
        # A helper enters its sandbox once it has started (WebContent after it loads FFmpeg), so one that has just
        # launched, such as a spare WebContent, is asked again a moment later.
        if unsandboxed:
            time.sleep(2)
            unsandboxed = [(pid, name) for pid, name in unsandboxed
                           if pid_alive(pid) and sandbox_check(pid, None, 0) != 1]
        unsandboxed = [f"{pid} {name}" for pid, name in unsandboxed]
        details = {"processes": sorted(processes), "unsandboxed": unsandboxed,
                   "method": "sandbox_check() on every page, image, request, media, audio, video, WebRTC and drawing helper of "
                             "the copy's Ladybird framework"}
        if "ladybird-render" not in processes:
            raise CheckFailed("no WebContent process (ladybird-render) of the copy was found", details)
        if unsandboxed:
            raise CheckFailed(f"{len(unsandboxed)} of {len(processes)} Ladybird helpers run without a sandbox",
                              details)
        return {"evidence": f"all {len(processes)} Ladybird helpers ({', '.join(sorted(set(processes)))}) run in "
                            "the sandbox", **details}

    def check_ladybird_version(self) -> dict:
        tab = self.start_tab()
        user_agent = self.instance.eval("navigator.userAgent", tab)
        details = {"userAgent": user_agent}
        if "Ladybird/" not in (user_agent or ""):
            raise CheckFailed(f"the user agent is not Ladybird's: {user_agent!r}", details)
        return {"evidence": f"Ladybird's user agent: {user_agent}", **details}

    def check_webkit_version(self) -> dict:
        tab = self.start_tab()
        user_agent = self.instance.eval("navigator.userAgent", tab)
        details = {"userAgent": user_agent}
        if "Chrome/" in (user_agent or "") or not re.search(r"AppleWebKit/[\d.]+.*Version/[\d.]+ Safari/",
                                                            user_agent or ""):
            raise CheckFailed(f"the user agent is not Safari's: {user_agent!r}", details)
        return {"evidence": f"Safari's user agent, no Chrome token: {user_agent}", **details}

    def check_engine(self, major: int | None) -> dict:
        if self.options.engine == "webkit":
            return self.check_webkit_version()
        if self.options.engine == "ladybird":
            return self.check_ladybird_version()
        tab = self.start_tab()
        user_agent = self.instance.eval("navigator.userAgent", tab)
        brands = self.instance.eval(
            "navigator.userAgentData ? navigator.userAgentData.getHighEntropyValues(['fullVersionList'])"
            ".then(v => v.fullVersionList) : null", tab)
        ua_major = re.search(r"Chrome/(\d+)", user_agent or "")
        chromium = next((b for b in brands or [] if b.get("brand") == "Chromium"), None)
        details = {"userAgent": user_agent, "fullVersionList": brands}
        engine_plist = self.instance.engine_framework() / "Resources" / "Info.plist"
        if engine_plist.exists():
            details["engine_framework_version"] = Instance._read_plist(engine_plist).get("CFBundleShortVersionString")
        if major is None:
            raise CheckFailed(f"can't read the Chromium version from {CHROMIUM_VERSION_FILE} or the engine framework",
                              details)
        got = {int(ua_major.group(1)) if ua_major else None,
               int(chromium["version"].split(".")[0]) if chromium else None}
        if got != {major}:
            raise CheckFailed(f"expected Chromium {major}; userAgent Chrome/{ua_major and ua_major.group(1)}, "
                              f"userAgentData Chromium {chromium and chromium['version']}", details)
        return {"evidence": f"Chromium {chromium['version']} (userAgent Chrome/{major}), expected {major}",
                **details}

    def check_navigation(self) -> dict:
        tab = self.start_tab()
        # This foreground open is the first tab in a fresh window. A hidden page can still execute JS.
        state = json.loads(self.instance.control("state"))
        steps = {"startup_command_bar": state.get("command_bar")}
        if steps["startup_command_bar"] is not False:
            raise CheckFailed("the startup command bar covers the first foreground page", {"steps": steps})
        steps["script"] = self.instance.eval("document.getElementById('sum').textContent", tab)
        steps["navigate"] = self.instance.cli("navigate", "--tab", tab, self.server.url("two.html"))
        steps["navigated_title"] = self.instance.eval("document.title", tab)
        steps["back"] = self.instance.cli("back", "--tab", tab)
        steps["back_title"] = self.instance.eval("document.title", tab)
        steps["forward"] = self.instance.cli("forward", "--tab", tab)
        steps["forward_title"] = self.instance.eval("document.title", tab)
        steps["history_length"] = self.instance.eval("history.length", tab)
        expected = {"script": "42", "navigated_title": "Smoke Two", "back_title": "Smoke One",
                    "forward_title": "Smoke Two"}
        wrong = {k: steps[k] for k, v in expected.items() if steps[k] != v}
        if wrong:
            raise CheckFailed(f"unexpected values: {wrong}", {"steps": steps})
        if self.options.engine in ("webkit", "ladybird"):
            loaded = steps["loaded_frameworks"] = self.mapped_engines()
            if any(name != "OpenArc Ladybird" or self.options.engine != "ladybird" for name in loaded):
                raise CheckFailed(f"Unexpected engine after navigation (Chromium must stay unloaded): {loaded}",
                                  {"steps": steps})
        return {"evidence": "script wrote 42; navigate → 'Smoke Two'; back → 'Smoke One'; forward → 'Smoke Two'; "
                            f"history.length {steps['history_length']}", "steps": steps}

    def check_content_blocking(self) -> dict:
        """The built-in blocker stops a request its lists name and hides an element they name, on the page's site."""
        # EasyList hides nothing generic on 127.0.0.1 and localhost (@@://127.0.0.1$generichide); Chromium sends
        # *.localhost to the loopback address itself.
        tab = self.open_tab("blocking", self.server.url("blocking.html").replace("127.0.0.1", "blocker.localhost"))
        script = ("({ad: window.loads.ad || null, control: window.loads.control || null,"
                  " banner: getComputedStyle(document.getElementById('ad_banner')).display})")
        state = wait_until(lambda: (lambda v: v if isinstance(v, dict) and v.get("ad") and v.get("control")
                                    and v.get("banner") == "none" else None)(self.instance.eval(script, tab)), 15, 0.5)
        state = state or self.instance.eval(script, tab)
        details = {"state": state,
                   "method": "blocking.html at blocker.localhost loads pagead/conversion.js (EasyList: /pagead/conversion.js|$script) and "
                             "pagead/control.js from the fixture server, and has #ad_banner (EasyList: ###ad_banner)"}
        expected = {"ad": "failed", "control": "loaded", "banner": "none"}
        if not isinstance(state, dict) or any(state.get(k) != v for k, v in expected.items()):
            raise CheckFailed(f"expected {expected}, got {state!r}", details)
        return {"evidence": "the listed script failed to load while its twin loaded, and #ad_banner is hidden",
                **details}

    def check_webassembly(self) -> dict:
        """A page compiles and runs a WebAssembly module."""
        tab = self.open_tab("wasm", self.server.url("media.html"))
        # (module (func (export "add") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add))
        module = [0, 97, 115, 109, 1, 0, 0, 0, 1, 7, 1, 96, 2, 127, 127, 1, 127, 3, 2, 1, 0, 7, 7, 1, 3, 97, 100, 100,
                  0, 0, 10, 9, 1, 7, 0, 32, 0, 32, 1, 106, 11]
        since = time.time()
        value = self.instance.eval(
            f"WebAssembly.instantiate(new Uint8Array({module})).then(m => m.instance.exports.add(40, 2))", tab)
        time.sleep(2)
        reports = new_crash_reports(since, self.instance.app)
        details = {"value": value, "crash_reports": reports,
                   "method": "WebAssembly.instantiate of a module that adds two numbers, then crash reports of the "
                             "copy's processes written meanwhile"}
        if value != 42 or reports:
            raise CheckFailed(f"add(40, 2) returned {value!r}; crash reports: {reports or 'none'}", details)
        return {"evidence": "add(40, 2) = 42 in a compiled module, with no crash report", **details}

    def check_codecs(self) -> dict:
        tab = self.open_tab("media", self.server.url("media.html"))
        support = self.instance.eval(
            "({h264: document.createElement('video').canPlayType('video/mp4; codecs=\"avc1.42E01E\"'),"
            " aac: document.createElement('audio').canPlayType('audio/mp4; codecs=\"mp4a.40.2\"'),"
            " mseH264: window.MediaSource ? MediaSource.isTypeSupported('video/mp4; codecs=\"avc1.42E01E\"') : null,"
            " mseAAC: window.MediaSource ? MediaSource.isTypeSupported('audio/mp4; codecs=\"mp4a.40.2\"') : null})",
            tab)
        playback = self.instance.eval(
            "(async () => { const v = document.getElementById('video');"
            " const start = v.currentTime; let playError = null;"
            " try { await v.play(); } catch (e) { playError = String(e); }"
            " await new Promise(r => setTimeout(r, 1500));"
            " return {start, currentTime: v.currentTime, paused: v.paused, readyState: v.readyState,"
            " videoWidth: v.videoWidth, videoHeight: v.videoHeight,"
            " error: v.error ? v.error.code + ' ' + v.error.message : null, playError,"
            " decoded: v.getVideoPlaybackQuality ? v.getVideoPlaybackQuality().totalVideoFrames : null}; })()",
            tab)
        # A playing video moves to Picture in Picture when its tab is left: stop it first.
        self.instance.eval("document.getElementById('video').pause(); true", tab)
        self.instance.cli("close", tab)
        details = {"canPlayType": support, "playback": playback, "fixture": "h264-aac.mp4 (H.264 Constrained "
                   "Baseline + AAC LC, generated with ffmpeg's testsrc and sine sources)"}
        problems = []
        if support.get("h264") != "probably":
            problems.append(f"H.264 canPlayType {support.get('h264')!r}")
        if support.get("aac") != "probably":
            problems.append(f"AAC canPlayType {support.get('aac')!r}")
        if not playback or playback.get("error") or playback.get("playError"):
            problems.append(f"playback error {playback}")
        elif playback["currentTime"] <= playback["start"] + 0.3:
            problems.append(f"currentTime did not advance ({playback['start']} → {playback['currentTime']})")
        elif playback["videoWidth"] != 96:
            problems.append(f"videoWidth {playback['videoWidth']}, expected 96")
        if problems:
            raise CheckFailed("; ".join(problems), details)
        return {"evidence": f"canPlayType H.264 and AAC 'probably'; the fixture played "
                            f"{playback['start']:.2f} → {playback['currentTime']:.2f} s at "
                            f"{playback['videoWidth']}x{playback['videoHeight']}, "
                            f"{playback['decoded']} frames decoded", **details}

    def extension_answer(self, tab: str, timeout: float = 15) -> dict | None:
        """Asks the test extension again and waits for its fresh answer."""
        self.instance.eval("document.documentElement.removeAttribute('data-smoke-tabs');"
                           " document.dispatchEvent(new Event('smoke-tabs-refresh')); true", tab)

        def answer():
            raw = self.instance.eval("document.documentElement.getAttribute('data-smoke-tabs')", tab)
            return json.loads(raw) if raw else None

        return wait_until(answer, timeout, 0.5)

    def check_agent_actions(self) -> dict:
        """The agent CLI reads and drives a page alike on every engine: snapshot refs, fill, keys, clicks, scroll."""
        tab = self.open_tab("agent", self.server.url("agent.html"))
        self.select(tab)
        steps: dict = {}
        outline = self.instance.cli("snapshot", "--tab", tab, "-i")["snapshot"]
        steps["snapshot"] = outline
        refs = {}
        for role, name in (("textbox", "Name"), ("button", "Go"), ("checkbox", "Keep"), ("button", "Far")):
            found = re.search(rf'- {role} "{name}" \[ref=(e\d+)\]', outline)
            if not found:
                raise CheckFailed(f"the interactive snapshot has no {role} \"{name}\" with a ref", {"steps": steps})
            refs[name] = "@" + found.group(1)
        self.instance.cli("fill", "--tab", tab, refs["Name"], "smoke")
        self.instance.cli("type", "--tab", tab, "test")
        self.instance.cli("press", "--tab", tab, "Enter")
        self.instance.cli("click", "--tab", tab, refs["Go"])
        self.instance.cli("click", "--tab", tab, refs["Keep"])
        self.instance.cli("mouse", "--tab", tab, "scroll", "200", "200", "300")
        steps["wheel"] = wait_until(lambda: self.instance.eval("Math.round(scrollY)", tab), 5, 0.2)
        self.instance.cli("click", "--tab", tab, "#far")
        steps["read"] = self.instance.cli("read", "--tab", tab, "h1").get("text")
        result = wait_until(lambda: (lambda v: v if v and v.get("far") else None)(
            self.instance.eval("window.smoke", tab)), 10, 0.5)
        steps["page"] = result
        expected = {"enter": {"trusted": True, "value": "smoketest"},
                    "keep": {"trusted": True, "checked": True}}
        wrong = {key: (result or {}).get(key) for key, value in expected.items() if (result or {}).get(key) != value}
        go = (result or {}).get("go") or {}
        if go.get("trusted") is not True or go.get("value") != "smoketest":
            wrong["go"] = go
        far = (result or {}).get("far") or {}
        if far.get("trusted") is not True or not far.get("scrolled"):
            wrong["far"] = far
        if not steps["wheel"]:
            wrong["wheel"] = steps["wheel"]
        if steps["read"] != "Agent actions":
            wrong["read"] = steps["read"]
        self.instance.cli("close", tab)
        details = {"method": "agent.html: `snapshot -i` gives refs for the field, the buttons and the checkbox; "
                             "fill, type, press Enter, click by ref and by selector act on them; the page records "
                             "each event and whether it was trusted", "steps": steps}
        if wrong:
            raise CheckFailed(f"unexpected page state: {wrong}", details)
        activation = "with user activation" if go.get("activation") else "user activation not reported"
        return {"evidence": f"snapshot gave 4 refs; fill + type wrote 'smoketest'; Enter, the Go click ({activation}), "
                            f"the checkbox and a click 3000 px down (scrolled to {far['scrolled']}) arrived as "
                            "trusted events", **details}

    def check_page_accessibility(self) -> dict:
        """The shown page is part of its window's accessibility tree, where VoiceOver looks for it."""
        self.require_window()
        tab = self.open_tab("page-accessibility", self.server.url("agent.html"))
        self.select(tab)
        window = wait_until(lambda: next((w for w in self.copy_windows().values()
                                          if w.get("title") == "Smoke Agent" and w.get("is_on_screen")), None), 10, 0.5)
        if not window:
            raise CheckFailed("no browser window titled Smoke Agent showed the fixture")
        wanted = {"heading": ("Agent actions", r"Agent actions"), "button": ("Go", r"Button.*\bGo\b"),
                  "link": ("Open results", r"Link.*Open results")}
        found: dict = {}
        tree: dict = {}

        # Chrome builds a page's tree once something asks the app for its role, as VoiceOver does first and cua-driver
        # does not, and other engines once something reads the window: the first reads can come back without it.
        def read() -> bool:
            for name, (query, pattern) in wanted.items():
                row = find_row(self.cua.state(self.instance.pid, window["window_id"], query=query,
                                              max_elements=2000), pattern)
                if row:
                    found[name] = row[1][:160]
            return len(found) == len(wanted)

        role_error = read_app_role(self.instance.pid)
        if not wait_until(read, 20, 1):
            tree = self.cua.state(self.instance.pid, window["window_id"], max_elements=2000)
        self.instance.cli("close", tab)
        details = {"method": "agent.html in the shown window, read through macOS accessibility (cua-driver) once "
                             f"the app was asked for its role (AXError {role_error})",
                   "rows": found}
        missing = sorted(set(wanted) - set(found))
        if missing:
            details["tree"] = [text[:160] for _, text in tree_rows(tree)][:80]
            raise CheckFailed(f"the window's accessibility tree lacks the page's {', '.join(missing)}", details)
        return {"evidence": "the window's accessibility tree holds the page's heading, button and link", **details}

    def check_agent_changes(self) -> dict:
        """Actions answer with what they changed after the page settles; a covered or disabled target is handled;
        a batch runs several commands in one call."""
        tab = self.open_tab("agent-changes", self.server.url("agent-changes.html"))
        self.select(tab)
        steps: dict = {}
        outline = self.instance.cli("snapshot", "--tab", tab, "-i")["snapshot"]
        refs = {}
        for role, name in (("textbox", "Title"), ("button", "Save"), ("button", "Load results"),
                           ("button", "Under the banner"), ("button", "Accept"), ("link", "Next page"),
                           ("button", "Delete draft"), ("button", "Notify"), ("button", "Choose a file")):
            found = re.search(rf'- {role} "{name}" \[ref=(e\d+)\]', outline)
            if not found:
                raise CheckFailed(f"the interactive snapshot has no {role} \"{name}\" with a ref",
                                  {"snapshot": outline})
            refs[name] = "@" + found.group(1)
        steps["refs"] = refs
        wrong = {}
        # Results come from a 700 ms request: settling waits for it, and the answer lists them with refs.
        loaded = self.instance.cli("click", "--tab", tab, refs["Load results"])
        steps["load"] = loaded.get("changes")
        if not re.search(r'^\+ link "Gamma" \[ref=e\d+\]', steps["load"] or "", re.M):
            wrong["load"] = steps["load"]
        # Dialogs never stop the page: an alert is accepted, a confirm is dismissed until the agent answers it.
        notified = self.instance.cli("click", "--tab", tab, refs["Notify"]).get("changes") or ""
        dismissed = self.instance.cli("click", "--tab", tab, refs["Delete draft"]).get("changes") or ""
        self.instance.cli("dialog", "--tab", tab, "accept")
        accepted = self.instance.cli("click", "--tab", tab, refs["Delete draft"]).get("changes") or ""
        steps["dialogs"] = [notified, dismissed, accepted]
        if ('alert "Draft saved" was accepted' not in notified
                or 'confirm "Delete this draft?" was dismissed' not in dismissed
                or 'confirm "Delete this draft?" was accepted' not in accepted):
            wrong["dialogs"] = steps["dialogs"]
        # A drop zone that opens a hidden file field takes files without a file picker showing.
        upload_file = self.instance.out_dir / "agent-upload.txt"
        upload_file.write_text("smoke upload")
        self.instance.cli("upload", "--tab", tab, refs["Choose a file"], str(upload_file))
        uploaded = wait_until(lambda: (self.instance.eval("window.smoke.uploaded", tab) or None), 5, 0.25)
        steps["upload"] = uploaded
        if uploaded != {"name": "agent-upload.txt", "text": "smoke upload"}:
            wrong["upload"] = uploaded
        # The banner covers this button: the click fails and names it instead of landing on the banner.
        try:
            self.instance.cli("click", "--tab", tab, refs["Under the banner"])
            wrong["covered"] = "the click went through"
        except RuntimeError as error:
            steps["covered"] = str(error)
            if "Cookies" not in str(error):
                wrong["covered"] = str(error)
        # One batch: fill the title, wait out Save's 400 ms delay, click it, accept the banner.
        env = agent_env(self.instance.socket)
        script = (f'fill --tab {tab} {refs["Title"]} "Smoke title"\n'
                  f'click --tab {tab} {refs["Save"]}\n'
                  f'click --tab {tab} {refs["Accept"]}\n')
        batch = subprocess.run([str(self.instance.cli_path), "batch"], input=script, text=True,
                               capture_output=True, timeout=60, env=env, check=False)
        steps["batch"] = batch.stdout.strip()
        if batch.returncode != 0 or "failed:" in batch.stdout or "[3] click" not in batch.stdout:
            wrong["batch"] = (batch.stdout + batch.stderr).strip()[:600]
        if "- button \"Accept\"" not in batch.stdout and "removed" not in batch.stdout:
            wrong["batch-accept"] = "accepting the banner did not report it gone"
        # The banner is gone: its button's ref says so instead of acting on a detached element.
        try:
            self.instance.cli("click", "--tab", tab, refs["Accept"])
            wrong["gone"] = "a click on the removed Accept button went through"
        except RuntimeError as error:
            steps["gone"] = str(error)
            if "gone from the page" not in str(error) or "Accept" not in str(error):
                wrong["gone"] = str(error)
        # Keep the original refs for the entire check. A fresh snapshot here could mask a stale-ref bug.
        probe = ("({page: window.smoke || {}, url: location.href, timeOrigin: performance.timeOrigin,"
                 " next: document.getElementById('next')?.href || null})")
        before = self.instance.eval(probe, tab)
        page = before.pop("page")
        steps["before_navigation"] = before
        if before["url"] != self.server.url("agent-changes.html") or before["next"] != self.server.url("two.html"):
            wrong["before_navigation"] = before
        steps["page"] = page
        if (page.get("saved") or {}).get("title") != "Smoke title":
            wrong["saved"] = page.get("saved")
        if not page.get("deleted"):
            wrong["deleted"] = "the accepted confirm didn't reach the page"
        # A navigation answers with the new address and the new page's controls.
        try:
            moved = self.instance.cli("click", "--tab", tab, refs["Next page"])
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            # Record whether the document changed before the click. Preserve the first error even if
            # the page or the copy is no longer available for the diagnostic read or cleanup.
            try:
                steps["navigation_failure"] = self.instance.eval(probe, tab)
            except (RuntimeError, subprocess.TimeoutExpired) as read_error:
                steps["navigation_failure"] = str(read_error)
            try:
                self.instance.cli("close", tab)
            except (RuntimeError, subprocess.TimeoutExpired) as close_error:
                steps["close_error"] = str(close_error)
            raise CheckFailed(f"Next page: {error}", {"steps": steps, "wrong": wrong}) from error
        steps["navigate"] = moved.get("changes")
        if "two.html" not in (steps["navigate"] or "").split("\n")[0]:
            wrong["navigate"] = steps["navigate"]
        # A ref from the page before the navigation names nothing on the new one.
        try:
            self.instance.cli("click", "--tab", tab, refs["Title"])
            wrong["earlier"] = "a ref from the previous page acted on the new one"
        except RuntimeError as error:
            steps["earlier"] = str(error)
            if "earlier page" not in str(error):
                wrong["earlier"] = str(error)
        self.instance.cli("close", tab)
        details = {"method": "agent-changes.html: results from a 700 ms request after a click, a Save button enabled "
                             "400 ms after typing, a fixed cookie banner over a button, a link to two.html",
                   "steps": steps}
        if wrong:
            raise CheckFailed(f"unexpected answers: {wrong}", details)
        return {"evidence": "the late results came back as + links with refs; the covered click named the "
                            "Cookies dialog; a 3-step batch filled, waited for Save and accepted the banner; "
                            "the link answered with url: … two.html", **details}

    def check_agent_sessions(self) -> dict:
        """An agent's commands go to its own background tab: it can't act on or close the person's tab unless it
        takes it with `here`, and another agent doesn't see its tab."""
        person = self.open_tab("agent-person", self.server.url("index.html"))
        self.select(person)
        steps: dict = {}
        wrong = {}
        try:
            self.instance.cli("snapshot", "-i", session="smoke-a")
            wrong["no-tab"] = "a fresh agent acted on the person's tab"
        except RuntimeError as error:
            steps["no-tab"] = str(error)
        opened = self.instance.cli("open", self.server.url("agent.html"), session="smoke-a")
        steps["open"] = opened
        tabs = {tab["id"]: tab for tab in self.instance.cli("tabs", session="smoke-a")}
        mine = tabs.get(opened.get("tab")) or {}
        if mine.get("selected") or not mine.get("current") or not mine.get("yours"):
            wrong["open"] = mine
        if not (tabs.get(person) or {}).get("selected"):
            wrong["person-tab"] = "opening the agent's tab took the person's view"
        title = self.instance.cli("read", "h1", session="smoke-a").get("text")
        if title != "Agent actions":
            wrong["read"] = title
        # The agent's tab stays behind the person's, yet its click and keys arrive as a person's do.
        self.instance.cli("fill", "#name", "bg", session="smoke-a")
        self.instance.cli("press", "Enter", session="smoke-a")
        self.instance.cli("click", "#go", session="smoke-a")
        page = self.instance.eval("window.smoke", opened.get("tab")) or {}
        steps["background-input"] = page
        if (page.get("go") or {}).get("trusted") is not True or (page.get("enter") or {}).get("trusted") is not True:
            wrong["background-input"] = page
        if not wait_until(lambda: next((t for t in self.instance.cli("tabs") if t["id"] == person), {}).get("selected"),
                          3, 0.25):
            wrong["person-view"] = "the agent's input took the person's view"
        try:
            self.instance.cli("close", "--tab", person, session="smoke-a")
            wrong["close"] = "the agent closed the person's tab"
        except RuntimeError as error:
            steps["close"] = str(error)
        try:
            self.instance.cli("read", session="smoke-b")
            wrong["other-session"] = "another agent reached the first one's tab"
        except RuntimeError:
            pass

        def agent(*args: str):
            return self.instance.cli(*args, session="smoke-a")

        # The JS context is per conversation. Reopening the CLI and loading another
        # document must keep it, while a reset must leave the target tab alone.
        agent("repl", "const title = await page.read('h1'); page.reload()")
        if agent("repl", "title").get("text") != title:
            wrong["repl-navigation"] = "lost a binding on reload"
        if self.instance.cli("repl", "typeof title", session="smoke-b").get("text") != "undefined":
            wrong["repl-isolation"] = "another session read a binding"
        try:
            agent("repl", f"page.use({json.dumps(person)})")
            wrong["repl-use"] = "the REPL reached the person's tab"
        except RuntimeError:
            pass
        agent("repl", "--reset")
        if agent("repl", "[typeof title, page.tabs().length].join(',')").get("text") != "undefined,1":
            wrong["repl-reset"] = "reset kept a binding or lost the tab"
        agent("repl", "--reset")
        self.instance.cli("repl", "--reset", session="smoke-b")
        fields = agent("form")["snapshot"]
        self.instance.eval("document.getElementById('reveal').type = 'text'; true", opened["tab"])
        if "fixture-marker" in fields or "fixture-marker" in agent("snapshot")["snapshot"]:
            wrong["password"] = "the password field value was exposed"
        if "Name" not in fields or "Open results" not in agent("find", "results")["snapshot"]:
            wrong["filtered"] = "missing field or link"
        agent("fill", "#name", "untouched")
        try:
            agent("fill", "#form", "misdirected")
            wrong["fill"] = "accepted a non-editable target"
        except RuntimeError:
            pass
        self.instance.eval("window.focus(); true", opened["tab"])
        agent("press", "Shift+Tab")
        for role, name, value in (("Date", "Day", "2026-11-12"), ("InputTime", "Start", "09:30")):
            ref = re.search(rf'- {role} "{name}" \[ref=(e[0-9]+)\]', fields)
            if not ref:
                wrong[name] = "missing field ref"
                continue
            agent("fill", "@" + ref[1], value)
        agent("mouse", "drag", "20", "210", "60", "240")
        values = self.instance.eval("[document.querySelector('#name').value, document.querySelector('#day').value,"
                                    "document.querySelector('#start').value, window.smoke.shiftTab, window.smoke.drag]",
                                    opened["tab"])
        if values != ["untouched", "2026-11-12", "09:30", True, True]:
            wrong["input"] = values
        steps["popup"] = agent("click", "#child")
        # The tab can come a moment after the click's answer (Ladybird, in a long run).
        children = wait_until(
            lambda: [t for t in agent("tabs") if t.get("yours") and t["id"] != opened["tab"]], 3, 0.1) or []
        if len(children) != 1 or children[0].get("selected") or children[0].get("current"):
            wrong["popup"] = children
        else:
            child = children[0]["id"]
            agent("use", child)
            # Selecting a popup does not wait for its initial about:blank to navigate.
            agent("wait", "h1")
            heading = agent("read", "h1")
            if heading.get("tab") != child or heading.get("text") != "Results":
                wrong["use"] = {"expected": child, "read": heading}
            agent("handoff")
            tabs = {t["id"]: t for t in agent("tabs")}
            if tabs[child].get("yours") or not tabs[opened["tab"]].get("current") or not tabs[person].get("selected"):
                wrong["handoff"] = tabs
            self.instance.cli("close", child)

        # Keep the same document through a URL change during a double click.
        self.instance.eval("""document.getElementById('child').addEventListener('click',
            () => history.pushState(null, '', '#clicked'), {once:true}); true""", opened["tab"])
        before_ids = {t["id"] for t in agent("tabs")}
        steps["double-click"] = agent("dblclick", "#child", "--no-changes")
        observed = {}

        def duplicate():
            observed.update((t["id"], t) for t in agent("tabs") if t["id"] not in before_ids)
            return len(observed) > 1

        wait_until(duplicate, 4, 0.25)
        added = list(observed.values())
        steps["double-click-tabs"] = added
        if (len(added) != 1 or not added[0].get("yours") or added[0].get("selected")
                or added[0].get("current") or not added[0].get("url", "").endswith("/read.html")):
            wrong["double-click"] = added
        for tab in added:
            if tab.get("yours"):
                agent("close", tab["id"])

        if self.instance.engine == "chrome":
            # With noopener Chrome may hand the popup to the last focused page in the profile.
            # Even with two agents open, the real initiator must get it, with its request intact.
            self.instance.eval("""document.getElementById('go').onclick = () => {
                window.pendingClick = true; fetch('/slow?ms=1200');
            }; true""", opened["tab"])
            with ThreadPoolExecutor(1) as pool:
                action = pool.submit(agent, "click", "#go")
                if not wait_until(lambda: self.instance.eval("!!window.pendingClick", opened["tab"]), 4, 0.1):
                    wrong["parallel"] = "click did not start"
                other = self.instance.cli("open", self.server.url("agent.html"), session="smoke-b")["tab"]
                changes = action.result().get("changes", "")
                if other in changes:
                    wrong["parallel"] = changes
            self.instance.eval("""document.body.insertAdjacentHTML('afterbegin',
                `<button id="async">Delayed</button>
                <form action="agent-submit" target="_blank" method="post">
                <input name="test" value="confirm"><button id="post">Submit</button></form>
                <a id="explicit" href="read.html" rel="opener" target="_blank">With opener</a>`);
                document.querySelector('#async').onclick = () =>
                  setTimeout(() => window.open('read.html','_blank','noopener'), 50); true""", opened["tab"])
            for selector, heading, opener, method in (("#async", "Results", False, "click"),
                                                       ("#post", "Submitted", False, "click"),
                                                       ("#explicit", "Results", True, "click"),
                                                       ("#child", "Results", False, "click"),
                                                       ("#explicit", "Results", True, "dblclick")):
                ids = {t["id"] for t in agent("tabs")}
                agent(method, selector)
                if method == "dblclick":
                    observed.clear()
                    before_ids = ids
                    wait_until(duplicate, 4, 0.25)
                    created = list(observed.values())
                    steps["double-click-opener"] = created
                else:
                    created = wait_until(lambda: [t for t in agent("tabs") if t["id"] not in ids], 3, 0.1)
                if not created or len(created) != 1:
                    wrong[selector] = created
                    continue
                popup = created[0]
                child = popup["id"]
                if not popup.get("yours") or popup.get("selected") or popup.get("current"):
                    wrong[selector] = popup
                    self.instance.cli("close", child)
                    continue
                agent("use", child)
                agent("wait", "h1")
                actual = self.instance.eval(
                    "[document.querySelector('h1').textContent, !!window.opener, document.referrer]", child)
                steps[selector] = actual
                if actual != [heading, opener, self.server.url("agent.html")]:
                    wrong[selector] = actual
                agent("close")
                tabs = {t["id"]: t for t in self.instance.cli("tabs", session="smoke-b")}
                if not tabs[person].get("selected") or not tabs[other].get("current"):
                    wrong[selector] = "changed the selected tab or the other session's target"
            self.instance.cli("close", session="smoke-b")
        here = self.instance.cli("here", session="smoke-b")
        if here.get("tab") != person:
            wrong["here"] = here.get("tab")
        self.instance.cli("close", session="smoke-a")
        left = {tab["id"] for tab in self.instance.cli("tabs")}
        if opened.get("tab") in left or person not in left:
            wrong["closed"] = sorted(left)
        self.instance.cli("close", person)
        details = {"method": "session smoke-a opens agent.html beside the person's selected tab; session smoke-b "
                             "takes the person's tab with `here`", "steps": steps}
        if wrong:
            raise CheckFailed(f"unexpected session behaviour: {wrong}", details)
        return {"evidence": "a new agent had no tab; `open` stayed in the background as its tab; it couldn't close "
                            "the person's tab; a second agent didn't see it and took the person's page with "
                            "`here`; `close` closed only the agent's tab", **details}

    def check_agent_read(self) -> dict:
        """`read` prints the main content laid out for an agent, and reads several addresses in background tabs."""
        tab = self.open_tab("agent-read", self.server.url("read.html"))
        text = self.instance.cli("read", "--tab", tab, "--links").get("text") or ""
        wanted = ["scope: the page shows 1–20 of 340", "# Results", "- Brass desk lamp", "| Name | Price |",
                  "| Brass desk lamp | $40 |", "[buying guide](" + self.server.url("guide") + ")"]
        missing = [line for line in wanted if line not in text]
        if "Hidden text" in text or "Shop" in text:
            missing.append("left out: the hidden paragraph and the menu outside the main content")
        before = {t["id"] for t in self.instance.cli("tabs")}
        pages = self.instance.cli("read", self.server.url("read.html"), self.server.url("agent.html")).get("text") or ""
        # A tab closes a moment after it is asked to; one an earlier check closed may still be closing.
        closed = wait_until(lambda: not ({t["id"] for t in self.instance.cli("tabs")} - before), 5, 0.25)
        if pages.count("## ") != 2 or "# Agent actions" not in pages:
            missing.append(f"two pages read: {pages[:300]!r}")
        if not closed:
            missing.append("the reading tabs stayed open")
        self.instance.cli("close", tab)
        details = {"method": "read.html: a 6-link menu, a main element with a heading, a pagination line, a list, "
                             "a table, a link and a hidden paragraph", "text": text, "pages": pages[:600]}
        if missing:
            raise CheckFailed(f"read missed: {missing}", details)
        return {"evidence": "read printed the scope line, the heading, list items, table rows and the linked "
                            "address, left out the menu and hidden text, and read two addresses in tabs it "
                            "closed", **details}

    def check_extension_tabs(self) -> dict:
        tab = self.start_tab()
        # A tab that was never shown must be visible to extensions too.
        self.open_tab("extra", self.server.url("two.html?extra"))
        self.select(tab)
        answer = self.extension_answer(tab)
        tabs = self.instance.cli("tabs")
        details = {"extension_answer": answer, "openarc_tabs": tabs,
                   "method": "--load-extension with script/smoke_test/fixtures/extension; its content script "
                             "asks the service worker for chrome.tabs.query({}) and writes the answer into the page"}
        if answer is None:
            has_runtime = self.instance.eval("typeof chrome !== 'undefined' && !!chrome.runtime", tab)
            raise CheckFailed(f"the test extension's content script never answered (chrome.runtime in page: "
                              f"{has_runtime}); the extension may not have loaded", details)
        if "error" in answer:
            raise CheckFailed(f"chrome.tabs.query failed: {answer['error']}", details)
        expected_urls = sorted(t["url"] for t in tabs)
        seen_urls = sorted(answer.get("urls", []))
        details["expected_urls"] = expected_urls
        fixtures = {url for url in expected_urls if url.startswith(f"http://127.0.0.1:{self.server.port}/")}
        if answer["count"] != len(tabs):
            raise CheckFailed(f"chrome.tabs.query saw {answer['count']} tab(s), openarc tabs lists {len(tabs)}",
                              details)
        if not fixtures <= set(seen_urls):
            raise CheckFailed(f"chrome.tabs.query missed {sorted(fixtures - set(seen_urls))}", details)
        return {"evidence": f"chrome.tabs.query({{}}) returned {answer['count']} tab(s), as many as openarc tabs "
                            f"lists, including the {len(fixtures)} fixture tabs, one never shown", **details}

    def check_userscripts(self) -> dict:
        """A userscript installed with `openarc scripts install` runs where its header says, in the world it asks
        for; a change to its file applies to the next page, and `uninstall` removes it."""
        work = self.out_dir / "userscript"
        work.mkdir(exist_ok=True)
        script = work / "smoke.user.js"
        script.write_text((FIXTURES / "userscript" / "smoke.user.js").read_text().replace("MARKER", "first"))
        read = "document.documentElement.dataset.smokeUserscript || null"
        details: dict = {"method": "openarc scripts install/test/list/uninstall with a fixture script for "
                                   "http://127.0.0.1/two.html*, read back with openarc eval"}
        installed = self.instance.cli("scripts", "install", str(script))
        details["install"] = installed
        installed_file = Path(installed["path"])

        def marker(url: str):
            tab = self.open_tab("userscript", url)
            value = wait_until(lambda: self.instance.eval(read, tab), 5, 0.5)
            self.instance.cli("close", tab)
            return value

        def status():
            listed = self.instance.cli("scripts", "list")
            return listed, set(listed.get("status", {}).values())

        # Every engine's pages run the scripts themselves.
        listed, _ = status()
        details["list"] = listed
        first = marker(self.server.url("two.html?run"))
        skipped = marker(self.server.url("two.html?skip"))
        elsewhere = marker(self.server.url("index.html"))
        details.update(first=first, skipped=skipped, elsewhere=elsewhere)
        if first != "first":
            details["extension_state"] = self.userscripts_extension_state()
            raise CheckFailed(f"the script didn't run on two.html (marker {first!r})", details)
        if skipped or elsewhere:
            raise CheckFailed(f"the script ran where its rules leave it out (skip: {skipped!r}, index: "
                              f"{elsewhere!r})", details)
        tested = self.instance.cli("scripts", "test", str(script), "--url", self.server.url("two.html?test"))
        details["test"] = tested
        if not any("smoke userscript ran first" in line for line in tested.get("logs", [])):
            raise CheckFailed(f"scripts test didn't report the script's log: {tested}", details)
        installed_file.write_text(installed_file.read_text().replace('"first"', '"second"'))
        time.sleep(1.5)
        second = wait_until(lambda: (lambda v: v if v == "second" else None)(marker(self.server.url("two.html?again"))),
                            15, 1)
        details["after_edit"] = second
        if second != "second":
            raise CheckFailed("an edit to the installed file didn't reach the next page", details)
        bundler = os.environ.get("OPENARC_ESBUILD") or shutil.which("esbuild")
        if bundler:
            typed = self.instance.cli("scripts", "install", str(FIXTURES / "userscript" / "typed.user.ts"))
            tab = self.open_tab("userscript-typed", self.server.url("two.html?typed"))
            details["typed"] = wait_until(
                lambda: self.instance.eval("document.documentElement.dataset.smokeTyped || null", tab), 10, 0.5)
            self.instance.cli("close", tab)
            self.instance.cli("scripts", "uninstall", typed["slug"])
            if details["typed"] != "typed":
                raise CheckFailed("a TypeScript script with an import, bundled by esbuild, didn't run", details)
        else:
            details["typed"] = "skipped: no esbuild (set OPENARC_ESBUILD or put it on PATH)"
        details["uninstall"] = self.instance.cli("scripts", "uninstall", "smoke-userscript")
        time.sleep(1.5)
        gone = marker(self.server.url("two.html?gone"))
        details["after_uninstall"] = gone
        if gone:
            raise CheckFailed(f"the script still ran after uninstall (marker {gone!r})", details)
        typed = "a bundled TypeScript script ran, " if details["typed"] == "typed" else ""
        return {"evidence": "installed, ran on two.html only (not on its @exclude-match or index.html), "
                            f"scripts test printed its log, {typed}an edit applied to the next page and uninstall "
                            "removed it", **details}

    def userscripts_extension_state(self) -> list:
        """The generated extension's record in each profile's preferences: its state and why it is off."""
        found = []
        for profile in self.instance.profile_dirs():
            for name in ("Secure Preferences", "Preferences"):
                try:
                    settings = json.loads((profile / name).read_text()).get("extensions", {}).get("settings", {})
                except (OSError, ValueError):
                    continue
                for extension_id, record in settings.items():
                    if "Userscripts" in str(record.get("path", "")):
                        found.append({"profile": profile.name, "file": name, "id": extension_id,
                                      **{k: record.get(k) for k in ("state", "disable_reasons", "location",
                                                                    "path", "granted_permissions",
                                                                    "withholding_permissions")}})
        return found

    def check_passkeys(self) -> dict:
        tab = self.start_tab()
        values = self.instance.eval(
            "(async () => { const out = {hasPublicKeyCredential: typeof PublicKeyCredential === 'function'};"
            " try { out.uvpaa = await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable(); }"
            " catch (e) { out.uvpaaError = String(e); }"
            " try { out.capabilities = await PublicKeyCredential.getClientCapabilities(); }"
            " catch (e) { out.capabilitiesError = String(e); }"
            " return out; })()", tab)
        if not values.get("hasPublicKeyCredential") or "uvpaaError" in values or "capabilitiesError" in values:
            raise CheckFailed(f"WebAuthn calls failed: {values}", values)
        note = ("" if values["uvpaa"] else
                "; false is expected here: the copy is re-signed without the webauthn keychain group")
        return {"status": "pass" if values["uvpaa"] else "warn",
                "evidence": f"isUserVerifyingPlatformAuthenticatorAvailable() → {values['uvpaa']}; "
                            f"getClientCapabilities() returned {len(values['capabilities'] or {})} keys{note}",
                **values}

    def check_media_devices(self) -> dict:
        tab = self.start_tab()
        # Device enumeration waits for a page in view; Ladybird keeps it waiting in a background tab.
        self.select(tab)
        values = self.instance.eval(
            "(async () => ({mediaDevices: !!navigator.mediaDevices, secure: isSecureContext,"
            " getDisplayMedia: typeof navigator.mediaDevices?.getDisplayMedia,"
            " getUserMedia: typeof navigator.mediaDevices?.getUserMedia,"
            " devices: navigator.mediaDevices"
            "   ? (await navigator.mediaDevices.enumerateDevices()).map(d => d.kind) : null}))()", tab)
        if not values.get("mediaDevices") or any(
                values.get(name) != "function" for name in ("getUserMedia", "getDisplayMedia")):
            raise CheckFailed(f"navigator.mediaDevices is incomplete: {values}", values)
        return {"evidence": f"navigator.mediaDevices present; getUserMedia and getDisplayMedia are functions; "
                            f"enumerateDevices listed {len(values['devices'])} device(s)", **values}

    def check_history_title(self) -> dict:
        """One navigation, even when a page updates its title several times."""
        url = self.server.url("two.html?history-title")
        tab = self.instance.cli("open", url, timeout=60)["tab"]
        observed = []

        def matches():
            rows = self.instance.cli("history", "--limit", "100") or []
            observed[:] = [row for row in rows if row.get("url") == url]
            return len(observed) == 1 and observed[0].get("title") == title

        try:
            for title in ("Smoke Two", "Reading", "Finished"):
                if title != "Smoke Two":
                    self.instance.eval(f"document.title = {json.dumps(title)}", tab)
                if not wait_until(matches, 15, 0.5) or observed[0].get("visits") != 1:
                    raise CheckFailed(f"expected one visit titled {title!r}", {"url": url, "rows": observed})
            return {"evidence": "one visit after two title changes", "row": observed[0]}
        finally:
            self.instance.cli("close", tab)

    def check_history(self) -> dict:
        """Visited pages come back in OpenArc's history on every engine; Chromium engines also keep them in History."""
        wanted = [self.server.url("index.html"), self.server.url("two.html")]
        prefix = f"http://127.0.0.1:{self.server.port}/"
        # Only create the missing visit when the caller skipped the navigation check.
        if self.options.only and "page-load-js-navigation" not in self.options.only:
            self.instance.cli("navigate", "--tab", self.start_tab(), wanted[1])

        # A renderer can announce the next title before the previous address changes.
        # Matching just URLs would miss two entries both titled "Smoke Two".
        expected = dict(zip(wanted, ["Smoke One", "Smoke Two"]))
        observed = {}

        def listed():
            nonlocal observed
            rows = self.instance.cli("history", "--limit", "100") or []
            observed = {page["url"]: page.get("title") for page in rows if page["url"] in expected}
            return {page["url"] for page in rows} if observed == expected else None

        urls = wait_until(listed, 15, 1)
        details = {"method": "`openarc history` (OpenArc's history: this session's pages and the engine's History "
                             "database) lists both fixture pages; on the Chrome engine the copy's profile History "
                             "database, which the history page reads, has them too"}
        details["fixture_titles"] = observed
        if not urls:
            raise CheckFailed("`openarc history` does not pair each fixture address with its title", details)
        details["cli"] = sorted(url for url in urls if url.startswith(prefix))
        evidence = "`openarc history` lists index.html and two.html"
        if reason := self.lacks("chromium-history"):
            return {"evidence": f"{evidence}; the History database is left out ({reason})", **details}

        def visited():
            found = {}
            for profile in self.instance.profile_dirs():
                with tempfile.TemporaryDirectory() as scratch:
                    copy = Path(scratch) / "History"
                    try:
                        shutil.copy(profile / "History", copy)
                        connection = sqlite3.connect(f"file:{copy}?mode=ro", uri=True)
                        rows = connection.execute(
                            "SELECT url, title, visit_count FROM urls WHERE url LIKE ?", (f"{prefix}%",)).fetchall()
                        connection.close()
                    except (OSError, sqlite3.Error):
                        continue
                for url, title, count in rows:
                    found[url] = {"title": title, "visit_count": count, "profile": profile.name}
            return found if all(url in found for url in wanted) else None

        # Chromium writes history in batches, about every ten seconds.
        found = wait_until(visited, 30, 2)
        details["rows"] = found
        if not found:
            raise CheckFailed(f"{wanted} did not reach the History database within 30 s", details)
        return {"evidence": f"{evidence}; {len(found)} fixture URL(s) in History, including both", **details}

    def page_pixels(self, tab: str, name: str, selectors: list[str]) -> dict:
        """The page's picture (`openarc screenshot`, which every engine answers) and the colour at the centre of each
        element, as relative luminance."""
        path = self.out_dir / f"{name}.png"
        path.unlink(missing_ok=True)
        self.instance.cli("screenshot", "--tab", tab, str(path))
        width, height, pixel = read_png(path)
        boxes = json.loads(self.instance.eval(
            "JSON.stringify({width: innerWidth, boxes: " + json.dumps(selectors) + ".map((s) => { "
            "const r = document.querySelector(s).getBoundingClientRect(); return [r.x + r.width / 2, r.y + 8]; })})",
            tab))
        scale = width / boxes["width"]
        values = {}
        for selector, (x, y) in zip(selectors, boxes["boxes"]):
            r, g, b = pixel(min(width - 1, int(x * scale)), min(height - 1, int(y * scale)))
            values[selector] = round(relative_luminance(r, g, b), 3)
        return {"screenshot": str(path), "luminance": values}

    def check_adaptive_dark_mode(self) -> dict:
        """Adaptive Dark Mode on every engine: with the appearance dark, Dark Mode for This Site turns a light page
        dark in the engine's own way while a dark header keeps its colour, a `light only` page stays light, and
        turning the site off brings its colours back."""
        style = run(["/usr/bin/defaults", "read", "-g", "AppleInterfaceStyle"], check=False).stdout.strip()
        if style != "Dark":
            raise CheckSkipped("the Mac's appearance is light, and Adaptive Dark Mode follows it")
        tab = self.open_tab("dark-mode", self.server.url("dark-mode.html"))
        self.select(tab)
        wait_until(lambda: self.instance.eval("document.readyState", tab) == "complete", 15, 0.5)
        steps: dict = {}
        details = {"method": "dark-mode.html (a #f5f5f5 panel on white under a #202124 header) shown; the colour at "
                             "the panel, header, gradient fill and masked icon in `openarc screenshot` before and "
                             "after `openarc command toggleSiteDarkMode`, then dark-mode-light-only.html "
                             "(meta color-scheme light only). The same command turns the site off",
                   "steps": steps}
        selectors = ["#panel", "#header", "#summary", "#glyph"]
        steps["before"] = self.page_pixels(tab, "dark-mode-before", selectors)

        # The script-based engines adjust computed gradient stops after the page's style rules.
        def settled_pixels(name: str, dark: bool):
            pixels = self.page_pixels(tab, name, selectors)
            values = pixels["luminance"]
            if dark:
                settled = values["#panel"] < 0.05 and values["#summary"] < 0.05 and values["#glyph"] > 0.5
            else:
                settled = values["#panel"] > 0.8 and values["#summary"] > 0.8 and values["#glyph"] < 0.1
            return pixels if settled else None

        self.instance.cli("command", "toggleSiteDarkMode")
        dark = wait_until(lambda: settled_pixels("dark-mode-on", True), 15, 1)
        steps["on"] = dark or self.page_pixels(tab, "dark-mode-on", selectors)
        if self.options.engine == "webkit":
            # A post-load override misses the first paint and subframes.
            framed = self.open_tab("dark-mode-frame", self.server.url("dark-mode-frame.html"))
            try:
                self.select(framed)
                sample = wait_until(lambda: self.instance.eval("window.sample || null", framed), 10)
                steps["loading"] = sample
                if not sample or sample["state"] == "complete":
                    raise CheckFailed("no background samples before load", details)
                for name in ("main", "frame"):
                    red, green, blue, alpha = sample[name]
                    if alpha != 255 or relative_luminance(red, green, blue) >= 0.05:
                        raise CheckFailed(f"light {name} background before load: {sample}", details)
                steps["loaded"] = self.page_pixels(framed, "dark-mode-frame", ["#panel", "#frame"])
                if max(steps["loaded"]["luminance"].values()) >= 0.05:
                    raise CheckFailed("light background after load", details)
            finally:
                self.instance.cli("close", framed)
        light_only = self.open_tab("dark-mode-light-only", self.server.url("dark-mode-light-only.html"))
        self.select(light_only)
        wait_until(lambda: self.instance.eval("document.readyState", light_only) == "complete", 15, 0.5)
        time.sleep(2)
        steps["light_only"] = self.page_pixels(light_only, "dark-mode-light-only", ["#panel"])
        self.instance.cli("close", light_only)
        self.select(tab)
        self.instance.cli("command", "toggleSiteDarkMode")
        restored = wait_until(lambda: settled_pixels("dark-mode-off", False), 15, 1)
        steps["off"] = restored or self.page_pixels(tab, "dark-mode-off", selectors)
        self.instance.cli("close", tab)
        details["screenshots"] = [step["screenshot"] for step in steps.values() if "screenshot" in step]
        before, on = steps["before"]["luminance"], steps["on"]["luminance"]
        if before["#panel"] < 0.8:
            raise CheckFailed(f"the panel was not light before: {before}", details)
        if not dark:
            raise CheckFailed(f"expected a dark panel, dark gradient fill and light masked icon: {on}", details)
        if before["#summary"] < 0.8 or before["#glyph"] > 0.1:
            raise CheckFailed(f"expected a light gradient fill and dark masked icon: {before}", details)
        if abs(on["#header"] - before["#header"]) > 0.02:
            raise CheckFailed(f"the dark header changed: {before['#header']} → {on['#header']}", details)
        if steps["light_only"]["luminance"]["#panel"] < 0.8:
            raise CheckFailed(f"the light only page turned dark: {steps['light_only']['luminance']}", details)
        if not restored:
            raise CheckFailed(f"turning the site off did not restore the page: {steps['off']['luminance']}", details)
        return {"evidence": f"panel luminance {before['#panel']} → {on['#panel']} with the header at "
                            f"{on['#header']}; the light only page stayed at "
                            f"{steps['light_only']['luminance']['#panel']}; off brought "
                            f"{steps['off']['luminance']['#panel']} back", **details}

    def check_webkit(self) -> dict:
        url = f"http://127.0.0.1:{self.webkit_server.port}/webkit.html"
        chromium_url = self.server.url("webkit.html")
        details = {"method": f"the copy's defaults route {url.rsplit('/', 1)[0]} to WebKit "
                             "(browser.settings.siteEngines, the rule Settings writes); the fixture's script puts "
                             "the engine it sees into the title, which `openarc tabs` lists"}
        tab = self.open_tab("webkit", url)
        control = self.open_tab("webkit-control", chromium_url)

        def titles():
            listed = {t["id"]: t["title"] for t in self.instance.cli("tabs")}
            pair = (listed.get(tab), listed.get(control))
            return pair if all(title and title.startswith("Engine ") and title != "Engine pending"
                               for title in pair) else None

        pair = wait_until(titles, 15, 0.5)
        details["titles"] = {"webkit_site": pair and pair[0], "chromium_site": pair and pair[1]}
        self.instance.cli("close", tab)
        self.instance.cli("close", control)
        if not pair:
            raise CheckFailed("the fixture's script did not set the titles within 15 s", details)
        if self.options.engine == "ladybird":
            # Ladybird's user agent names no engine the fixture knows, or Chrome for compatibility.
            if not pair or pair[0] != "Engine webkit 42" or pair[1] not in ("Engine other 42", "Engine chromium 42"):
                raise CheckFailed(f"titles {pair}, expected 'Engine webkit 42' and Ladybird's for the other site",
                                  details)
            return {"evidence": f"the WebKit-routed site's script reported 'Engine webkit 42'; the same page on "
                                f"Ladybird reported {pair[1]!r}", **details}
        if self.options.engine == "webkit":
            if pair != ("Engine webkit 42", "Engine webkit 42"):
                raise CheckFailed(f"titles {pair}, expected 'Engine webkit 42' for both sites", details)
            return {"evidence": "both the WebKit-routed site and the other one reported 'Engine webkit 42'",
                    **details}
        if pair != ("Engine webkit 42", "Engine chromium 42"):
            raise CheckFailed(f"titles {pair}, expected ('Engine webkit 42', 'Engine chromium 42')", details)
        return {"evidence": "the WebKit-routed site's script reported 'Engine webkit 42'; the same page on "
                            "another port reported 'Engine chromium 42'", **details}

    # MARK: Window checks (cua-driver)

    def require_window(self) -> dict:
        if not self.cua.available:
            raise CheckSkipped("cua-driver is not installed, so windows can't be read in the background")
        if not self.window:
            raise CheckFailed("no browser window of the copy was found through cua-driver list_windows")
        return self.window

    def permissions_tab(self) -> str:
        if "permissions" not in self.tabs:
            self.open_tab("permissions", self.server.url("permissions.html"))
        tab = self.tabs["permissions"]
        self.select(tab)
        return tab

    def find_bar(self, window_id: int) -> dict:
        """The find bar's query and what it says about the matches, read through accessibility."""
        tree = self.cua.state(self.instance.pid, window_id, max_elements=800).get("tree_markdown", "")
        query = re.search(r'AXTextField = "([^"]*)" \(Find in page', tree)
        if query is None and "browser.find.query" in tree:
            query = re.search(r'AXTextField \(Find in page', tree)
        result = re.findall(r'AXStaticText = "(\d+/\d+|\d+|NOT FOUND)"', tree)
        return {"shown": "browser.find.query" in tree,
                "query": query.group(1) if query and query.groups() else "",
                "result": result[0] if result else None}

    def check_find(self) -> dict:
        """Find in page on every engine: a typed query selects its first match and scrolls to it, Return steps to
        the next, and the bar counts both."""
        self.require_window()
        pid = self.instance.pid
        tab = self.open_tab("find", self.server.url("find.html"))
        self.select(tab)
        wait_until(lambda: self.instance.eval("typeof smokeFind", tab) == "function", 15, 0.5)
        # The browser window takes the shown tab's title; the Chrome engine's hidden window has the same size.
        window = wait_until(lambda: next((w for w in self.copy_windows().values()
                                          if w.get("title") == "Smoke Find" and w.get("is_on_screen")), None), 10, 0.5)
        if not window:
            raise CheckFailed("no browser window titled Smoke Find showed the fixture")
        window_id = window["window_id"]
        steps: dict = {}
        details = {"method": "find.html holds two matches 4000 px apart; `openarc command findInPage`, the query "
                             "typed and Return pressed in the background (cua-driver); the page reports which "
                             "match is in view, the bar's count is read through accessibility",
                   "steps": steps}

        def page() -> dict:
            return json.loads(self.instance.eval("smokeFind()", tab))

        # The command can land before the page is ready to search; the bar shows once it does. Edit > Find > Find…
        # runs the same command, but the shell enables its menu items only while its window is the active one.
        for attempt in range(4):
            try:
                if attempt < 3:
                    self.instance.cli("command", "findInPage")
                else:
                    self.cua.call("hotkey", {"pid": pid, "window_id": window_id, "keys": ["cmd", "f"]})
            except RuntimeError as error:  # no window takes the command yet
                steps.setdefault("command_errors", []).append(str(error)[:200])
                time.sleep(1)
                continue
            if wait_until(lambda: self.find_bar(window_id)["shown"], 5, 0.5):
                break
        else:
            details["screenshots"] = [self.shot("find-bar-missing", window_id)]
            raise CheckFailed("Find… showed no find bar", details)
        # The field by its identifier: the shell's focused field is not what accessibility calls the focused element.
        field = find_row(self.cua.state(pid, window_id, max_elements=800), r"id=browser\.find\.query")
        if not field:
            raise CheckFailed("the find bar has no field browser.find.query", details)
        self.cua.call("type_text", {"pid": pid, "window_id": window_id, "element_token": field[0],
                                    "text": "zebrafinch"})
        typed = wait_until(lambda: (lambda p: p if p["first"] else None)(page()), 10, 0.5)
        steps["typed"] = {"page": page(), "bar": self.find_bar(window_id)}
        self.cua.call("press_key", {"pid": pid, "window_id": window_id, "key": "return"})
        stepped = wait_until(lambda: (lambda p: p if p["second"] else None)(page()), 10, 0.5)
        steps["return"] = {"page": page(), "bar": self.find_bar(window_id)}
        details["screenshots"] = [self.shot("find-in-page", window_id)]
        self.cua.call("press_key", {"pid": pid, "window_id": window_id, "key": "escape"})
        closed = wait_until(lambda: not self.find_bar(window_id)["shown"], 5, 0.5)
        steps["closed"] = bool(closed)
        self.instance.cli("close", tab)
        if steps["typed"]["bar"]["query"] != "zebrafinch":
            raise CheckFailed(f"the query did not reach the find bar: {steps['typed']['bar']}", details)
        if not typed:
            raise CheckFailed(f"typing the query left the first match out of view: {steps['typed']}", details)
        if steps["typed"]["bar"]["result"] != "1/2":
            raise CheckFailed(f"the bar counted {steps['typed']['bar']['result']!r} for the typed query, "
                              "expected 1/2", details)
        if not stepped:
            raise CheckFailed(f"Return left the second match out of view: {steps['return']}", details)
        if steps["return"]["bar"]["result"] != "2/2":
            raise CheckFailed(f"the bar counted {steps['return']['bar']['result']!r} after Return, expected 2/2",
                              details)
        if not closed:
            raise CheckFailed("Escape did not close the find bar", details)
        return {"evidence": f"the typed query showed the first match (scrolled to {typed['scrollY']}, 1/2), "
                            f"Return the second (scrolled to {stepped['scrollY']}, 2/2); Escape closed the bar",
                **details}

    def check_theme(self) -> dict:
        """A theme file in the copy's config folder, picked with `openarc themes use`, changes the sidebar at once:
        taller rows, other fonts and colours, navigation buttons gone; an edit to the file applies live, and
        `themes use default` brings OpenArc's own look back."""
        window = self.require_window()
        pid, window_id = self.instance.pid, window["window_id"]
        tab = self.start_tab()
        self.select(tab)
        title = self.instance.eval("document.title", tab)
        folder = self.instance.config_dir / "themes"
        folder.mkdir(parents=True, exist_ok=True)
        theme = {
            "dark": {"sidebarRowText": "#ff3b30", "rowSelected": "rgba(255, 59, 48, 0.45)"},
            "light": {"sidebarRowText": "#ff3b30", "rowSelected": "rgba(255, 59, 48, 0.45)"},
            "type": {"family": "Courier New", "rowSize": 17},
            "metrics": {"rowHeight": 48, "rowRadius": 2},
            "layout": {"hide": ["navigationButtons"]},
            "icons": {"plus": "plus.circle.fill"},
        }
        (folder / "smoke.json").write_text(json.dumps(theme))
        details: dict = {"method": "themes/smoke.json written into the copy's config folder, picked with openarc "
                                   "themes use; the sidebar read through accessibility and captured before and after"}

        def back_button() -> str | None:
            found = find_row(self.cua.state(pid, window_id), r"button", r"\bback\b")
            return found[1] if found else None

        def tab_row() -> str | None:
            found = find_row(self.cua.state(pid, window_id), re.escape(title)) if title else None
            return found[1] if found else None

        details["back_before"] = back_button()
        details["row_before"] = tab_row()
        screenshots = [self.shot("theme-before", window_id)]
        listed = self.instance.cli("themes", "list")
        details["list"] = listed
        if "smoke" not in listed.get("themes", []):
            raise CheckFailed(f"themes list doesn't show smoke.json: {listed}", details)
        used = self.instance.cli("themes", "use", "smoke")
        details["used"] = used
        applied = used.get("applied", {})
        if used.get("active") != "smoke" or applied.get("rowHeight") != 48 or "navigationButtons" not in applied.get(
                "hidden", []) or used.get("problems"):
            raise CheckFailed(f"the theme didn't take: {used}", details)
        time.sleep(1.5)
        details["back_after"] = back_button()
        details["row_after"] = tab_row()
        screenshots.append(self.shot("theme-applied", window_id))
        details["screenshots"] = screenshots
        if details["back_before"] and details["back_after"]:
            raise CheckFailed("the theme hides navigationButtons, and Back is still in the sidebar", details)
        theme["metrics"]["rowHeight"] = 30
        (folder / "smoke.json").write_text(json.dumps(theme))
        edited = wait_until(lambda: (lambda value: value if value.get("applied", {}).get("rowHeight") == 30 else None)(
            self.instance.cli("themes", "list")), 10, 0.5)
        details["after_edit"] = edited and edited.get("applied")
        if not edited:
            raise CheckFailed("an edit to the active theme's file didn't apply", details)
        restored = self.instance.cli("themes", "use", "default")
        details["restored"] = restored.get("applied")
        time.sleep(1.5)
        screenshots.append(self.shot("theme-default", window_id))
        details["back_restored"] = back_button()
        if restored.get("active") is not None or restored.get("applied", {}).get("rowHeight") != 36:
            raise CheckFailed(f"themes use default left a theme on: {restored}", details)
        if details["back_before"] and not details["back_restored"]:
            raise CheckFailed("Back didn't come back with OpenArc's own look", details)
        hidden_note = "Back left the sidebar and came back" if details["back_before"] else \
            "Back sits in the toolbar in this copy, so hiding it wasn't seen in the sidebar"
        return {"evidence": f"smoke.json took (rows 48 pt, Courier New 17 pt, red row text); {hidden_note}; an edit "
                            "to 30 pt applied live; default restored 36 pt rows", **details}

    def check_plugins(self) -> dict:
        """The fixture plugin, copied into the copy's config folder, runs only after its consent sheet is approved;
        then its command answers through the sandboxed host with storage and its setting, its view shows in a
        panel, its toolbar button and command bar row appear, its tab.opening hook stops a tab, its theme applies,
        and turning it off takes all of that away."""
        window = self.require_window()
        pid, window_id = self.instance.pid, window["window_id"]
        self.select(self.start_tab())
        folder = self.instance.config_dir / "plugins" / "example"
        shutil.rmtree(folder, ignore_errors=True)
        shutil.copytree(FIXTURES / "plugins" / "example", folder)
        details: dict = {"method": "fixtures/plugins/example copied into the copy's config folder; openarc plugins "
                                   "enable while the consent sheet is pressed through accessibility (cua-driver); "
                                   "the rest through openarc and the window's accessibility tree"}

        def listed() -> dict:
            return next((p for p in self.instance.cli("plugins", "list").get("plugins", []) if p["name"] == "example"),
                        {})

        before = wait_until(lambda: listed() or None, 10, 0.5)
        details["before"] = before
        if not before or before.get("enabled") or before.get("problem"):
            raise CheckFailed(f"the plugin didn't list as off and readable: {before}", details)
        env = agent_env(self.instance.socket)
        enabling = subprocess.Popen([str(self.instance.cli_path), "--json", "plugins", "enable", "example"],
                                    env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        # The consent panel is a window of its own over the browser window, titled after the plugin.
        consent = wait_until(lambda: next((w for w in self.copy_windows().values()
                                           if w.get("title", "").startswith("Turn on") and w.get("is_on_screen")),
                                          None), 15, 0.5)
        screenshots = [self.shot("plugin-consent", window_id)]
        if not consent:
            enabling.kill()
            details["screenshots"] = screenshots
            raise CheckFailed("no consent panel appeared", details)
        state = self.cua.state(pid, consent["window_id"])
        button = find_row(state, r"button", r"Turn On\b(?! Smoke)")
        details["consent_panel"] = consent.get("title")
        details["consent_text"] = [text for _, text in tree_rows(state) if "tabs" in text][:6]
        if not button:
            enabling.kill()
            raise CheckFailed("the consent panel has no Turn On button", details)
        self.cua.press(pid, consent["window_id"], button[0])
        out, err = enabling.communicate(timeout=30)
        details["enable"] = (out or err).strip()[:300]
        running = wait_until(lambda: (lambda p: p if p.get("running") else None)(listed()), 15, 0.5)
        if not running:
            raise CheckFailed(f"the plugin didn't start after approval: {listed()}", details)

        first = self.instance.cli("plugins", "run", "example", "hello")
        second = self.instance.cli("plugins", "run", "example", "hello")
        details["hello"] = [first, second]
        if first.get("result", {}).get("count") != 1 or second.get("result", {}).get("count") != 2 \
                or first["result"].get("greeting") != "Hello from the smoke plugin":
            raise CheckFailed(f"the hello command didn't answer with its setting and stored count: {details['hello']}",
                              details)
        details["toast"] = listed().get("lastToast")

        # Two tabs of one title: each keeps its row in the view.
        twins = [self.instance.cli("open", "--background", self.server.url(f"two.html?twin-{n}"))["tab"] for n in "ab"]
        before_windows = set(self.copy_windows())
        view = self.instance.cli("plugins", "run", "example", "tabs")
        details["view"] = view
        panel = self.wait_new_window(before_windows, 10)
        if panel:
            screenshots.append(self.shot("plugin-view", panel["window_id"]))
        if view.get("result", {}).get("kind") != "List" or not panel:
            raise CheckFailed(f"the tabs view didn't show (answer {view}, panel {bool(panel)})", details)
        # The panel stays with its browser window: a floating one would sit over every other app.
        details["view_layer"] = panel.get("layer")
        if panel.get("layer") != 0:
            raise CheckFailed(f"the tabs view's panel floats over other apps (window layer {panel.get('layer')})",
                              details)

        # The tree lists a row by its buttons, one Open again for each tab. A new panel's first tree may hold only its
        # window's own buttons.
        def tab_rows() -> list:
            return [text for _, text in tree_rows(self.cua.state(pid, panel["window_id"])) if "(Open again)" in text]

        rows = wait_until(lambda: (lambda found: found if len(found) >= 3 else None)(tab_rows()), 5, 0.3) or tab_rows()
        details["view_rows"] = len(rows)
        if len(rows) < 3:
            raise CheckFailed(f"the tabs view lists {len(rows)} tabs, not the fixture's and two of one title", details)
        for tab in twins:
            self.instance.cli("close", tab)

        # A local page defaults to Developer Mode, whose toolbar replaces the site toolbar.
        # Use the fixture tab even if an earlier check left another page selected.
        self.select(self.start_tab())
        developer = wait_until(lambda: find_row(self.cua.state(pid, window_id), r"browser\.developer-toolbar\.site"), 3)
        if developer:
            self.instance.cli("command", "toggleDeveloperMode")
        self.instance.cli("command", "toggleSiteToolbar")
        button = wait_until(lambda: find_row(self.cua.state(pid, window_id), r"Smoke Hello",
                                             r"browser\.plugin\.toolbar\.example\.hello"), 5)
        details["toolbar_button"] = button and button[1]
        screenshots.append(self.shot("plugin-toolbar", window_id))
        if not details["toolbar_button"]:
            details["screenshots"] = screenshots
            self.instance.cli("command", "toggleSiteToolbar")
            raise CheckFailed("the plugin's toolbar button isn't in the site toolbar", details)
        self.instance.cli("commandbar", "Smoke Example")
        time.sleep(1)
        details["command_bar_row"] = (find_row(self.cua.state(pid, window_id), r"Say Hello") or (None, None))[1]
        screenshots.append(self.shot("plugin-command-bar", window_id))
        self.instance.cli("commandbar", "--close")
        if not details["command_bar_row"]:
            raise CheckFailed("the command bar didn't list the plugin's command", details)

        opened = self.instance.cli("plugins", "run", "example", "open")
        details["intent_open"] = opened
        new_tab = wait_until(lambda: next((t for t in self.instance.cli("tabs") if "from-plugin" in t.get("url", "")),
                                          None), 10, 0.5)
        if not opened.get("result", {}).get("opened") or not new_tab:
            raise CheckFailed(f"tabs.open didn't open a tab: {opened}", details)
        self.instance.cli("close", new_tab["id"])
        time.sleep(0.5)
        events = self.instance.cli("plugins", "run", "example", "hello")
        details["tab_events_seen"] = events.get("result", {}).get("seen")
        if not details["tab_events_seen"]:
            raise CheckFailed(f"the plugin heard no tab events: {events}", details)
        count = events["result"]["count"]

        def run_plugin(command: str) -> dict:
            return self.instance.cli("plugins", "run", "example", command).get("result", {})

        secret = run_plugin("secret")
        details["secret"] = secret
        if secret.get("value") != "smoke-secret" or secret.get("after") is not None:
            raise CheckFailed(f"the Keychain secret didn't round-trip: {secret}", details)
        fetched = run_plugin("fetch")
        details["fetch"] = fetched
        if fetched.get("status") != 200 or not fetched.get("title") or "refused" not in str(fetched.get("refused")):
            raise CheckFailed(f"net.fetch didn't reach the allowed host and refuse the other: {fetched}", details)

        arranged = run_plugin("arrange")
        details["arrange"] = arranged

        # Ladybird reports a new tab's address once its page starts loading, a moment after the tab is there.
        def arrange_positions() -> dict:
            order = [t["url"] for t in self.instance.cli("tabs")]
            return {key: next((i for i, url in enumerate(order) if key in url), None) for key in ("arrange-a", "arrange-b")}

        positions = wait_until(lambda: (lambda found: found if None not in found.values() else None)(arrange_positions()),
                               10, 0.5) or arrange_positions()
        details["arrange_order"] = positions
        if not arranged.get("group") or None in positions.values() or positions["arrange-b"] > positions["arrange-a"]:
            raise CheckFailed(f"tabs.group or tabs.move didn't take: {arranged}, order {positions}", details)
        for tab in arranged.get("opened", []):
            self.instance.cli("close", tab)

        moving = self.open_tab("plugin-navigation", self.server.url("two.html?nav-a"))
        # A navigation is a tab's address changing from one the plugins were told of: tab changes reach them
        # 100 ms apart at most, and the CLI opens and navigates a local page faster than that.
        time.sleep(0.5)
        self.instance.cli("navigate", "--tab", moving, self.server.url("index.html?nav-b"))
        heard = wait_until(lambda: (lambda value: value if "nav-b" in str(value) else None)(run_plugin("seen").get("lastNavigation")),
                           10, 0.5)
        details["navigation_event"] = heard
        # Closing the arranged tabs during a load used to leave Ladybird with
        # a disconnected page. A URL event alone does not prove the next page ran.
        details["navigation_document"] = wait_until(
            lambda: self.instance.eval("document.getElementById('sum')?.textContent === '42'", moving), 10)
        self.instance.cli("close", moving)
        if not details["navigation_document"]:
            raise CheckFailed("the page after closing the grouped tabs did not run its script", details)
        if not heard:
            raise CheckFailed("the plugin heard no navigation event for a tab that went to another page", details)

        # Links from another app reach the copy through LaunchServices, as a click in Mail would. Depending on
        # the copy's settings a link opens in a tab or a small window: both are looked for by page title.
        def link_pages() -> dict:
            titles = [w.get("title", "") for w in self.copy_windows().values() if w.get("is_on_screen")]
            urls = [t["url"] for t in self.instance.cli("tabs")]
            return {"redirected": "Smoke Find" in titles or any("link-redirected" in u for u in urls),
                    "dropped": "Smoke Media" in titles or any("link-blocked" in u for u in urls)}

        windows_before = set(self.copy_windows())
        subprocess.run(["/usr/bin/open", "-g", "-b", COPY_BUNDLE_ID, self.server.url("media.html?link-blocked")],
                       check=False, timeout=30)
        subprocess.run(["/usr/bin/open", "-g", "-b", COPY_BUNDLE_ID, self.server.url("two.html?link-redirect")],
                       check=False, timeout=30)
        links = wait_until(lambda: (lambda pages: pages if pages["redirected"] else None)(link_pages()), 15, 0.5)
        time.sleep(1)
        links = link_pages()
        details["link_opening"] = links
        details["link_windows"] = [self.copy_windows()[w].get("title") for w in set(self.copy_windows()) - windows_before]
        for tab in self.instance.cli("tabs"):
            if "link-redirected" in tab["url"]:
                self.instance.cli("close", tab["id"])
        if not links["redirected"] or links["dropped"]:
            raise CheckFailed("the link.opening hook didn't redirect one link from another app and drop the other",
                              details)

        # The tab's context menu lists the plugin's command; pressing it runs the command. `openarc ui` presses inside
        # the app: the menu and Settings open behind the other apps.
        start = self.start_tab()
        self.select(start)
        try:
            self.instance.cli("ui", "rclick", f"browser.sidebar.tab.{start}")
            details["tab_menu_item"] = self.instance.cli("ui", "click", "menuitem", "Smoke Example: Say Hello")
        except RuntimeError as error:
            self.instance.cli("ui", "press", "Escape")
            raise CheckFailed(f"the tab menu didn't run the plugin's command: {error}", details) from None
        # The menu runs the command once it closes. Asking for the count counts too.
        asked = 0

        def menu_ran() -> bool:
            nonlocal asked
            asked += 1
            details["count_after_menu"] = [count, run_plugin("hello").get("count"), asked]
            return details["count_after_menu"][1] == count + asked + 1

        if not wait_until(menu_ran, 3, 0.3):
            raise CheckFailed("the tab menu didn't run the plugin's command", details)

        # Settings › Plugins shows the plugin's text setting; what is typed there reaches the plugin.
        self.instance.cli("command", "openSettings")
        try:
            self.instance.cli("ui", "wait", "browser.settings.pane.plugins")
            self.instance.cli("ui", "click", "browser.settings.pane.plugins")
            self.instance.cli("ui", "fill", "browser.settings.plugin-example.greeting", "Ahoy from Settings")
            self.instance.cli("ui", "press", "Enter")
            picture = self.out_dir / "plugin-settings.png"
            self.instance.cli("ui", "screenshot", str(picture))
            screenshots.append(str(picture))
        except RuntimeError as error:
            details["settings_error"] = str(error)[:400]
        self.instance.cli("ui", "press", "Mod+W")
        greeting = run_plugin("hello").get("greeting")
        details["settings_greeting"] = greeting
        if greeting != "Ahoy from Settings":
            details["screenshots"] = screenshots
            raise CheckFailed(f"the Greeting setting didn't reach the plugin (got {greeting!r})", details)

        try:
            blocked = self.instance.cli("open", "--background", self.server.url("two.html?plugin-blocked"))
        except RuntimeError as error:
            blocked = str(error)
        details["blocked_open"] = blocked
        if "stopped" not in str(blocked):
            raise CheckFailed(f"the tab.opening hook didn't stop the tab: {blocked}", details)

        themes = self.instance.cli("themes", "list")
        details["plugin_theme"] = "plugin:example/ember" in themes.get("themes", [])
        used = self.instance.cli("themes", "use", "plugin:example/ember")
        details["plugin_theme_applied"] = used.get("applied")
        self.instance.cli("themes", "use", "default")
        if not details["plugin_theme"] or used.get("applied", {}).get("rowHeight") != 40:
            raise CheckFailed(f"the plugin's theme didn't apply: {used}", details)

        self.instance.cli("plugins", "disable", "example")
        after = listed()
        details["after_disable"] = {k: after.get(k) for k in ("enabled", "running")}
        allowed = self.instance.cli("open", "--background", self.server.url("two.html?plugin-blocked-after"))
        details["open_after_disable"] = allowed.get("url") if isinstance(allowed, dict) else allowed
        time.sleep(1)
        tree = self.cua.state(pid, window_id)
        details["toolbar_after_disable"] = (find_row(tree, r"Smoke Hello") or (None, None))[1]
        self.instance.cli("command", "toggleSiteToolbar")
        if developer:
            self.select(self.start_tab())
            self.instance.cli("command", "toggleDeveloperMode")
        details["screenshots"] = screenshots
        # The plugin's last toast fades after 3 s; later checks look for the copy's windows.
        time.sleep(3.5)
        if after.get("running") or after.get("enabled"):
            raise CheckFailed("the plugin kept running after disable", details)
        if not isinstance(allowed, dict):
            raise CheckFailed("a tab still didn't open after the plugin was turned off", details)
        if details["toolbar_after_disable"]:
            raise CheckFailed("the plugin's toolbar button stayed after disable", details)
        return {"status": "pass",
                "evidence": "the consent panel listed its reach and Turn On started it; hello answered with its "
                            "setting and a stored count (1, 2); the tabs view opened in a panel with a row for each "
                            "tab, two of one title too; its toolbar button "
                            "showed; the command bar listed it; tabs.open opened a tab and tab events reached it; a "
                            "Keychain secret round-tripped; net.fetch reached its host and was refused another; group "
                            "and move took; a navigation event arrived; link.opening redirected one link from another "
                            "app and dropped the other; its tab menu item ran it; its Settings field reached it; its "
                            "tab.opening hook stopped a tab; its theme applied; disable removed it all", **details}

    def check_print_preview(self) -> dict:
        window = self.require_window()
        tab = self.permissions_tab()
        before = set(self.copy_windows())
        self.instance.cli("click", "--tab", tab, "#print")
        preview = self.wait_new_window(before, 15)
        details = {"method": "clicks the fixture's Print button (window.print()); the engine's print preview "
                             "(Chromium's Print window, or macOS's print panel on WebKit and Ladybird) opens over "
                             "the browser window; Escape sent to it in the background (cua-driver press_key) "
                             "cancels it"}
        if not preview:
            details["screenshots"] = [self.shot("print-preview-missing", window["window_id"])]
            # A print dialog that opened out of sight holds its page: the later checks take a page of their own.
            self.tabs.pop("permissions", None)
            # Chrome anchors the preview to its hidden window, which the engine's layer puts over OpenArc's window
            # as soon as a page shows there (`activateInChrome`, chrome_page.mm), also in a copy that never is the
            # active app. An engine from before that left the hidden window where Chrome made it.
            host = next((w for w in self.copy_windows().values() if w.get("title") == "OpenArc Engine Host"), None)
            details["engine_host"] = host and {"bounds": host.get("bounds"), "on_screen": host.get("is_on_screen")}
            if host and host.get("bounds") != window["bounds"]:
                raise CheckFailed("no print preview window appeared within 15 s: the engine's hidden window, which "
                                  "the preview is a child of, is not over the browser window", details)
            raise CheckFailed("no print preview window appeared within 15 s", details)
        state = self.cua.state(self.instance.pid, preview["window_id"], max_elements=5)
        title = (find_row(state, r"AXWindow") or ("", ""))[1]
        # Chromium shows its preview in a window titled Print; WebKit and Ladybird show macOS's print panel, an
        # untitled window with Print and Cancel buttons.
        kind = "Print window" if '"Print"' in title else None
        if not kind:
            panel = self.cua.state(self.instance.pid, preview["window_id"], max_elements=400)
            if find_row(panel, r"AXButton", r'"Print"') and find_row(panel, r"AXButton", r'"Cancel"'):
                kind = "macOS print panel"
        details.update(window=preview, ax_window=title, kind=kind,
                       screenshots=[self.shot("print-preview", preview["window_id"])])
        inside = (window["bounds"]["x"] <= preview["bounds"]["x"]
                  and preview["bounds"]["x"] + preview["bounds"]["width"]
                  <= window["bounds"]["x"] + window["bounds"]["width"])
        self.cua.call("press_key", {"pid": self.instance.pid, "window_id": preview["window_id"], "key": "escape"})
        closed = wait_until(lambda: preview["window_id"] not in self.copy_windows(), 10, 0.5)
        responsive = self.instance.eval("6 * 7", tab)
        details.update(closed=bool(closed), page_after=responsive)
        if not kind:
            raise CheckFailed(f"a window appeared but it is no print preview: title {title!r}, no Print and Cancel "
                              "buttons", details)
        if not closed:
            raise CheckFailed("the print preview did not close on Escape", details)
        if responsive != 42:
            raise CheckFailed(f"the page did not answer after the preview closed ({responsive!r})", details)
        return {"evidence": f"a {preview['bounds']['width']:.0f}x{preview['bounds']['height']:.0f} {kind} "
                            f"opened {'over' if inside else 'beside'} the browser window; Escape closed it and the "
                            f"page still runs scripts", **details}

    def check_cast(self) -> dict:
        """View > Cast on a page with a video: the engine's Cast dialog opens over the page, not over its hidden
        window's toolbar, without bringing the copy forward, and searches for devices (none needed)."""
        window = self.require_window()
        pid = self.instance.pid
        tab = self.open_tab("cast", self.server.url("media.html"))
        self.select(tab)
        shown = wait_until(lambda: next((w for w in self.copy_windows().values()
                                         if w.get("title") == "Smoke Media" and w.get("is_on_screen")), None), 10, 0.5)
        if shown:
            window = shown
        others = {w["window_id"] for w in self.cua.call("list_windows", {}).get("windows", [])}
        before = set(self.copy_windows())
        details: dict = {"method": "View > Cast's action through the shell's control file on media.html; the "
                                   "dialog is the copy's new window, read through accessibility"}
        details["action"] = self.instance.control("action openarc::CastPage")
        dialog = self.wait_new_window(before, 10)
        if not dialog:
            details["screenshots"] = [self.shot("cast-missing", window["window_id"])]
            self.instance.cli("close", tab)
            raise CheckFailed("View > Cast showed no Cast dialog within 10 s", details)
        # The dialog searches for devices a moment after it shows.
        time.sleep(3)
        state = self.cua.state(pid, dialog["window_id"], max_elements=200)
        texts = [text for _, text in tree_rows(state)]
        details.update(window=window["bounds"], dialog=dialog["bounds"], dialog_texts=texts[:40],
                       screenshots=[self.shot("cast-dialog", dialog["window_id"]),
                                    self.shot("cast-page", window["window_id"])])
        # Prompts macOS shows for the copy (Local Network) come up as other processes' windows.
        prompts = [w for w in self.cua.call("list_windows", {}).get("windows", [])
                   if w["window_id"] not in others and w.get("pid") != pid and w.get("is_on_screen")]
        details["other_new_windows"] = [{k: w.get(k) for k in ("app_name", "title", "pid")} for w in prompts]
        page_x, page_w = window["bounds"]["x"], window["bounds"]["width"]
        box = dialog["bounds"]
        over_page = page_x <= box["x"] and box["x"] + box["width"] <= page_x + page_w and \
            window["bounds"]["y"] <= box["y"] < window["bounds"]["y"] + window["bounds"]["height"]
        self.cua.call("press_key", {"pid": pid, "window_id": dialog["window_id"], "key": "escape"})
        closed = wait_until(lambda: dialog["window_id"] not in self.copy_windows(), 5, 0.5)
        if not closed:
            self.instance.cli("close", tab)
            closed = wait_until(lambda: dialog["window_id"] not in self.copy_windows(), 5, 0.5)
        else:
            self.instance.cli("close", tab)
        details["closed"] = bool(closed)
        if not over_page:
            raise CheckFailed(f"the Cast dialog at {box} is not over the page's window {window['bounds']}", details)
        if not any("Cast" in text for text in texts):
            raise CheckFailed(f"the new window is no Cast dialog: {texts[:12]}", details)
        if not closed:
            raise CheckFailed("the Cast dialog did not close on Escape or with its tab", details)
        return {"evidence": f"a {box['width']:.0f}x{box['height']:.0f} Cast dialog opened over the page; "
                            f"it read {texts[:6]}; it closed", **details}

    def check_screen_share(self, state: str) -> dict:
        window = self.require_window()
        details = {"screen_recording": state,
                   "method": "clicks the fixture's Share button (getDisplayMedia needs a user gesture); OpenArc's "
                             "picker is a sheet on the browser window, read and pressed through its "
                             "accessibility ids browser.screen-share.share and .cancel"}
        if state in ("not determined", "unknown") and not self.options.allow_system_prompts:
            raise CheckSkipped(
                f"Screen Recording for {COPY_BUNDLE_ID} is {state}: opening the picker makes macOS ask, and that "
                f"prompt is a person's to answer. Allow or deny it once (rerun with --allow-system-prompts and "
                f"answer the prompt), and later runs check the picker without prompts", details)
        tab = self.permissions_tab()
        self.instance.cli("click", "--tab", tab, "#share")

        def sheet():
            current = self.cua.state(self.instance.pid, window["window_id"], query="browser.screen-share",
                                     max_elements=3000)
            share = find_row(current, r"browser\.screen-share\.share")
            cancel = find_row(current, r"browser\.screen-share\.cancel")
            return (current, share, cancel) if share and cancel else None

        found = wait_until(sheet, 15, 1)
        if not found:
            details["screenshots"] = [self.shot("screen-share-missing", window["window_id"])]
            raise CheckFailed("the screen-share picker did not appear within 15 s", details)
        time.sleep(2)  # the sources and their pictures load after the sheet shows
        current = self.cua.state(self.instance.pid, window["window_id"], max_elements=3000)
        rows = [text for _, text in tree_rows(current)]
        start = next((i for i, text in enumerate(rows) if "screen-share" in text.lower() or "share" in text.lower()),
                     0)
        details["picker_rows"] = rows[max(0, start - 40):start + 40]
        details["screenshots"] = [self.shot("screen-share-picker", window["window_id"])]
        if state == "allowed":
            def share_source(tree, kind, *labels):
                source = find_row(tree, rf"browser\.screen-share\.source\.{kind}\.", *labels)
                if not source:
                    raise CheckFailed(f"no {kind} source in the picker", details)
                self.cua.press(self.instance.pid, window["window_id"], source[0])
                selected = sheet()
                if not selected:
                    raise CheckFailed("selecting a source closed the picker before Share", details)
                self.cua.press(self.instance.pid, window["window_id"], selected[1][0])

            share_source(current, "screen")
            result = self.page_value(tab, "share", 20)
            details["result"] = result
            if not result or not result.get("ok"):
                raise CheckFailed(f"sharing the first source failed: {result}", details)
            target = self.instance.cli("open", "--background", self.server.url("two.html?share-tab"))["tab"]
            try:
                if not wait_until(lambda: self.instance.eval("document.title === 'Smoke Two'", target), 10):
                    raise CheckFailed("the share target did not finish loading", details)
                self.instance.eval('document.title = "Smoke Share Target"', target)
                self.instance.cli("click", "--tab", tab, "#share")

                def tab_picker():
                    tree = self.cua.state(self.instance.pid, window["window_id"], max_elements=3000)
                    return tree if find_row(tree, r"browser\.screen-share\.source\.tab\.", "Smoke Share Target") else None

                picker = wait_until(tab_picker, 15, 0.5)
                if not picker:
                    raise CheckFailed("the picker did not list the other tab", details)
                share_source(picker, "tab", "Smoke Share Target")
                capture = self.page_value(tab, "share", 20)
                details["tab_result"] = capture
                if not capture or not capture.get("ok") or capture.get("surface") != "browser":
                    raise CheckFailed(f"sharing the tab failed: {capture}", details)
            finally:
                self.instance.cli("close", target)
            return {"evidence": f"the picker gave a {result.get('surface')} track for the screen and a "
                                "browser track for the tab, both stopped at once", **details}
        cancel = find_row(current, r"browser\.screen-share\.cancel")
        self.cua.press(self.instance.pid, window["window_id"], cancel[0])
        result = self.page_value(tab, "share", 15)
        details["result"] = result
        if not result or result.get("ok") or result.get("name") != "NotAllowedError":
            raise CheckFailed(f"Cancel did not reject getDisplayMedia with NotAllowedError: {result}", details)
        return {"status": "warn",
                "evidence": f"the picker sheet opened (Screen Recording for the copy: {state}, so it offers the "
                            f"main screen only); Cancel rejected getDisplayMedia with NotAllowedError. Picking a "
                            f"source needs Screen Recording allowed for {COPY_BUNDLE_ID}", **details}

    def focus_extension_fixture(self, window: dict) -> None:
        # The engine needs a focused page for the toolbar action. A CLI selection alone
        # can leave the command bar up. Both start fixtures are blank below the heading.
        target = {"pid": self.instance.pid, "window_id": window["window_id"]}
        state = json.loads(self.instance.control("state"))
        if state.get("command_bar"):
            self.cua.call("press_key", {**target, "key": "escape"})
            if not wait_until(lambda: json.loads(self.instance.control("state")).get("command_bar") is False, 3, 0.2):
                raise CheckFailed("the command bar still covers the extension fixture")
        image = self.cua.call("get_window_state", {
            **target, "include_accessibility_tree": False,
            "screenshot_out_file": str(self.out_dir / "extension-page.png"),
        })
        self.cua.call("click", {**target, "x": image["screenshot_width"] * 0.7,
                                "y": image["screenshot_height"] * 0.75, "button": "left"})

    def shown_title(self) -> str:
        return json.loads(self.instance.control("state")).get("shown") or ""

    def answer_page_dialog(self, window: dict, height: float, asked: str, button: str, answer: str, name: str,
                           details: dict) -> None:
        """Presses the page at `height` of the window, which has to bring up Chrome's dialog over the window, and presses
        the dialog's `button`; the page's title says `asked`, then `answer`."""
        pid, bounds = self.instance.pid, window["bounds"]
        before = set(self.copy_windows())
        image = self.cua.call("get_window_state", {
            "pid": pid, "window_id": window["window_id"], "include_accessibility_tree": False,
            "screenshot_out_file": str(self.out_dir / f"{name}-page.png")})
        self.cua.call("click", {"pid": pid, "window_id": window["window_id"], "button": "left",
                                "x": image["screenshot_width"] * 0.6, "y": image["screenshot_height"] * height})
        if not wait_until(lambda: self.shown_title() == asked, 5):
            raise CheckFailed(f"the page's button did not ask: {self.shown_title()!r}, not {asked!r}", details)
        dialog = self.wait_new_window(before, 5)
        if not dialog:
            details["screenshots"].append(self.shot(f"{name}-missing", window["window_id"]))
            raise CheckFailed(f"{asked}: no dialog", details)
        # Chrome takes no answer in the dialog's first half second.
        time.sleep(1)
        # Chrome builds the dialog's accessibility tree once it is first read.
        for _ in range(10):
            state = self.cua.state(pid, dialog["window_id"], max_elements=100)
            if row := find_row(state, "button", rf"\b{button}\b"):
                break
            time.sleep(0.5)
        details["dialogs"].append({"bounds": dialog["bounds"], "texts": [text for _, text in tree_rows(state)][:20]})
        details["screenshots"].append(self.shot(name, dialog["window_id"]))
        box = dialog["bounds"]
        if not (bounds["x"] <= box["x"] and box["x"] + box["width"] <= bounds["x"] + bounds["width"]
                and bounds["y"] <= box["y"] < bounds["y"] + bounds["height"]):
            raise CheckFailed(f"{asked}: the dialog at {box} is not over the window {bounds}", details)
        if not row:
            raise CheckFailed(f"{asked}: no {button} button in the dialog", details)
        self.cua.press(pid, dialog["window_id"], row[0])
        if not wait_until(lambda: self.shown_title() == answer, 5):
            raise CheckFailed(f"{button} did not answer: {self.shown_title()!r}", details)
        if not wait_until(lambda: not self.copy_windows().get(dialog["window_id"], {}).get("is_on_screen"), 5):
            raise CheckFailed(f"the dialog stayed after {button}", details)

    def check_device_pickers(self) -> dict:
        """Chrome's pickers of USB, serial, HID and Bluetooth devices come up over the page and Cancel answers the page.
        Bluetooth's is asked for only once macOS has a decision on the copy's Bluetooth, else it would ask the person."""
        window = self.require_window()
        tab = self.open_tab("devices", self.server.url("devices.html"))
        # The last tab opened is the active one of Chrome's hidden window; the page that asks is another.
        later = self.instance.cli("open", self.server.url("two.html"), timeout=60)["tab"]
        self.select(later)
        self.select(tab)
        if not wait_until(lambda: self.shown_title() == "Devices ready", 10):
            raise CheckFailed(f"the page did not load: {self.shown_title()!r}")
        details: dict = {"dialogs": [], "screenshots": []}
        width = float(self.instance.eval("innerWidth", tab))
        pickers = [(0.2, "USB", "NotFoundError"), (0.45, "Serial", "NotFoundError"), (0.7, "HID", "none")]
        if tcc_state("kTCCServiceBluetoothAlways", COPY_BUNDLE_ID) in ("allowed", "denied"):
            pickers.append((0.9, "Bluetooth", "NotFoundError"))
        for height, name, error in pickers:
            self.answer_page_dialog(window, height, f"{name} asked", "Cancel", f"{name} refused {error}",
                                    f"device-picker-{name.lower()}", details)
            # Not on the address bar of Chrome's hidden window, which is over OpenArc's sidebar.
            box, bounds = details["dialogs"][-1]["bounds"], window["bounds"]
            middle = bounds["x"] + bounds["width"] - width / 2
            if abs(box["x"] + box["width"] / 2 - middle) > 20:
                raise CheckFailed(f"the {name} picker at {box} is not in the middle of the page, {middle:.0f}", details)
        for opened in (later, tab):
            self.instance.cli("close", opened)
        names = ", ".join(name for _, name, _ in pickers)
        return {"evidence": f"Cancel answered the pickers over the page: {names}", **details}

    def check_extension_dialogs(self) -> dict:
        """Chrome's own dialogs about an extension come up over the page and answer: a permission it asks for, refused
        and granted, and its removal, refused. Over Chrome's hidden window the extension would wait forever."""
        window = self.require_window()
        name = json.loads((FIXTURES / "extension/manifest.json").read_text())["name"]
        if not any(line.split(" ", 1)[-1].startswith(name) for line in self.instance.control("extensions").splitlines()):
            raise CheckFailed(f"missing extension {name}")
        start = self.start_tab()
        self.select(start)
        # The content script listens once the page has loaded.
        wait_until(lambda: self.instance.eval("document.documentElement.hasAttribute('data-smoke-tabs')", start), 10)
        self.instance.eval("document.dispatchEvent(new Event('smoke-dialogs')); true", start)

        title = self.shown_title
        if not wait_until(lambda: title() == "Dialogs ready", 10):
            raise CheckFailed(f"the extension's page did not load: {title()!r}")
        details: dict = {"dialogs": [], "screenshots": []}
        for height, asked, button, answer in ((0.3, "Permission asked", "Deny", "Permission refused"),
                                              (0.3, "Permission asked", "Allow", "Permission granted"),
                                              (0.75, "Removal asked", "Cancel", "Removal refused")):
            self.answer_page_dialog(window, height, asked, button, answer, f"extension-dialog-{button.lower()}", details)
        # The page goes: other checks read every tab's address, and this one is no web address.
        self.instance.control("action openarc::CloseTab")
        if not wait_until(lambda: title() != answer, 5):
            raise CheckFailed("the extension's page did not close", details)
        return {"evidence": "Deny, Allow and Cancel answered the permission and removal dialogs over the page", **details}

    def check_extension_side_panel(self) -> dict:
        window = self.require_window()
        tab = self.start_tab()
        self.select(tab)
        self.focus_extension_fixture(window)
        name = json.loads((FIXTURES / "extension/manifest.json").read_text())["name"]
        listed = self.instance.control("extensions")
        extension = next((line.split(" ", 1)[0] for line in listed.splitlines()
                          if line.split(" ", 1)[-1].startswith(name)), None)
        if not extension:
            raise CheckFailed(f"missing extension {name}")

        def signal(action):
            if not wait_until(lambda: self.instance.eval(
                    f"document.documentElement.getAttribute('data-smoke-{action}')", tab) == "true", 6):
                raise CheckFailed(f"extension didn't confirm {action}")

        def request(action):
            self.instance.eval(f"document.dispatchEvent(new Event('smoke-{action}')); true", tab)
            signal(action)

        def visible():
            return json.loads(self.instance.control("state"))["side_panel"]

        shots = []

        def check_header(label, detached):
            # Sample away from the title and close button. The mint page starts at
            # y=44 under the OpenArc toolbar, or continues through the header.
            deadline = time.monotonic() + 5
            while True:
                time.sleep(0.35)
                shot = self.shot(label, window["window_id"])
                if not shot:
                    raise CheckFailed("could not capture the extension panel")
                width, _, pixel = read_png(Path(shot))
                scale = width / window["bounds"]["width"]
                header, gap, body = (pixel(width - round(80 * scale), round(y * scale)) for y in (26, 40, 50))
                mint = body[1] > body[0] + 25 and body[2] > body[0] + 15
                matching = [max(abs(a - b) for a, b in zip(sample, body)) <= 6 for sample in (header, gap)]
                if mint and all(match != detached for match in matching):
                    shots.append(shot)
                    return
                if time.monotonic() >= deadline:
                    raise CheckFailed(f"unexpected panel colors in {label}: {header}, {gap}, {body}")

        def check_toolbar_buttons(width, height):
            for button in ("site.reload", "site.copy-url", "site.controls", "site.split-view", "extension-panel.close"):
                bounds = self.instance.control(f"anchor browser.{button}")
                if bounds.startswith("error") or list(map(float, bounds.split()[2:4])) != [width, height]:
                    raise CheckFailed(f"expected a {width} × {height} pt toolbar button for {button}, got {bounds}")

        before = set(self.copy_windows())
        self.instance.control(f"open-extension {extension}")
        popup = self.wait_new_window(before)
        if not popup:
            raise CheckFailed("no popup for the self-close check")
        if not wait_until(lambda: self.instance.eval(
                "document.dispatchEvent(new Event('smoke-self-close')); "
                "document.documentElement.getAttribute('data-smoke-self-close')", tab) == "true", 5):
            raise CheckFailed("the popup did not acknowledge window.close()")
        if not wait_until(lambda: popup["window_id"] not in self.copy_windows()
                          and not json.loads(self.instance.control("state"))["extension_popup"], 5):
            raise CheckFailed("window.close() left an empty extension window")
        # Localhost starts with the developer bar in place of either site toolbar.
        # Toggling it reloads the page, so wait for the new content script.
        def toggle_developer_bar():
            self.instance.eval("document.documentElement.removeAttribute('data-smoke-tabs'); true", tab)
            self.instance.control("action openarc::ToggleDeveloperMode")
            if not wait_until(lambda: self.instance.eval(
                    "document.documentElement.getAttribute('data-smoke-tabs')", tab), 8):
                raise CheckFailed("the fixture did not reload after toggling developer mode")

        toggle_developer_bar()
        try:
            request("panel-mode")
            for attempt in range(2):
                self.instance.eval("document.documentElement.removeAttribute('data-smoke-panel-ready'); true", tab)
                result = self.instance.control(f"open-extension {extension}")
                if result not in ("ok", "handled"):
                    raise CheckFailed(f"panel action was rejected: {result}")
                signal("panel-ready")
                if not visible():
                    raise CheckFailed("panel loaded outside the visible shell")
                if attempt == 0:
                    check_header("extension-side-panel", False)
                    self.instance.control("pref-flag browser.settings.openArcToolbar 1")
                    try:
                        self.instance.control("action openarc::ToggleSiteToolbar")
                        check_header("extension-panel-toolbar", True)
                        check_toolbar_buttons(28, 28)
                        self.instance.control("pref-flag browser.settings.openArcToolbar 0")
                        check_header("extension-panel-page-toolbar", False)
                        check_toolbar_buttons(32, 24)
                    finally:
                        self.instance.control("pref-flag browser.settings.openArcToolbar 0")
                        if json.loads(self.instance.control("state"))["toolbar"]:
                            self.instance.control("action openarc::ToggleSiteToolbar")
                self.instance.eval("document.documentElement.removeAttribute('data-smoke-panel-close'); true", tab)
                request("panel-close")
                if not wait_until(lambda: not visible(), 5):
                    raise CheckFailed("sidePanel.close left the panel open")
                time.sleep(0.2)
        finally:
            try:
                request("popup-mode")
            finally:
                toggle_developer_bar()
        return {"evidence": "The action opened the tab-specific URL twice. Each panel reached its tab "
                            "and closed through chrome.sidePanel.close. Only the OpenArc toolbar lifted the header "
                            "above the panel.", "screenshots": shots}

    def check_extension_popup(self) -> dict:
        window = self.require_window()
        tab = self.start_tab()
        self.select(tab)
        self.focus_extension_fixture(window)
        title = self.instance.eval("document.title", tab)
        url = self.instance.eval("location.href", tab)
        # The copy always runs in the background. An extension can ask the
        # foreground browser to show a panel, but cannot steal focus from it.
        self.instance.eval("document.dispatchEvent(new Event('smoke-open-popup')); true", tab)
        reply = wait_until(lambda: self.instance.eval(
            "document.documentElement.getAttribute('data-smoke-open-popup')", tab), 7)
        denial = json.loads(reply) if reply else None
        if denial != {"opened": False, "error": "Could not find an active browser window."}:
            raise CheckFailed("chrome.action.openPopup must reject a background window", {"reply": denial})
        first = self.check_popup_round(window, tab, title, url, "")
        first["background_open_popup"] = denial
        # Do not click or select the page again. Either would repair a lost active-tab
        # association and hide a failure on the second press of the same action.
        try:
            second = self.check_popup_round(window, tab, title, url, "-reopened", first["popup_report"]["at"])
        except CheckFailed as error:
            error.details["first"] = first
            raise
        second["first"] = first
        second["evidence"] += ". Reopening without refocusing the page gave a fresh matching URL and title."
        return second

    def check_popup_round(self, window: dict, tab: str, title: str, url: str, suffix: str,
                          previous: int = 0) -> dict:
        before = set(self.copy_windows())
        extension_name = json.loads((FIXTURES / "extension" / "manifest.json").read_text())["name"]
        # The extension's action, as Extensions > its name and its pinned button run it.
        listed = self.instance.control("extensions")
        extension = next((line.split(" ", 1)[0] for line in listed.splitlines()
                          if line.split(" ", 1)[-1].startswith(extension_name)), None)
        details = {"extensions": listed[:400],
                   "method": f"{extension_name}'s action through the shell's control file (open-extension); the popup "
                             f"page sends its chrome.tabs.query({{active: true, currentWindow: true}}) result to the "
                             f"service worker, which the content script puts into the page for `openarc eval`"}
        if not extension:
            raise CheckFailed(f"the shell lists no extension named {extension_name}", details)
        details["action"] = self.instance.control(f"open-extension {extension}")
        if details["action"].startswith("error: no popup"):
            raise CheckFailed("no extension popup after clicking the selected fixture page", details)
        popup = self.wait_new_window(before, 10)
        if not popup:
            details["screenshots"] = [self.shot("extension-popup-missing" + suffix, window["window_id"])]
            raise CheckFailed("no popup window appeared within 10 s", details)
        owner_id, popup_id = window["window_id"], popup["window_id"]
        report = last = None

        def fresh_report():
            nonlocal report, last
            raw = self.instance.eval("document.documentElement.getAttribute('data-smoke-popup')", tab)
            report = json.loads(raw) if raw else None
            # The fixture is 260 CSS px wide with two 8 px body margins. Width
            # and height can settle in different frames. Refresh the worker's
            # answer and require two consecutive readings for the same action.
            if report and report.get("at", 0) > previous and report == last:
                viewport = report.get("viewport")
                if viewport and viewport[0] == 276 and viewport[1] != 200:
                    return True
            last = report
            self.instance.eval("document.dispatchEvent(new Event('smoke-popup-refresh')); true", tab)
            return False

        fresh = wait_until(fresh_report, 10, 0.5)
        details["popup_report"] = report

        def panel_state():
            try:
                state = json.loads(self.instance.control("state"))
                return state.get("extension_popup"), state.get("extension_popup_escaped")
            except (ValueError, AttributeError):
                return None, None

        live = self.copy_windows()
        if owner_id not in live or popup_id not in live or panel_state() != (True, False):
            raise CheckFailed("owner and extension popup must both be open before Escape", details)
        details.update(window=live[popup_id], screenshots=[self.shot("extension-popup" + suffix, popup_id)])
        # Closing a sheet can leave the background process without a key window.
        # Address the popup directly. Asking AX for focus may dismiss it before Escape.
        details["escape_target"] = popup_id
        ax = ROOT / "script/gpui_shell/parity/ax.swift"
        details["escape_sent"] = run(["/usr/bin/xcrun", "swift", str(ax), "escape",
                                      str(self.instance.pid), str(popup_id)]).stdout.strip()

        def dismissed():
            live = self.copy_windows()
            opened, escaped = panel_state()
            details["windows_after_escape"] = sorted(live)
            details["shell_popup_after_escape"] = opened
            details["shell_received_escape"] = escaped
            return owner_id in live and popup_id not in live and opened is False and escaped is True

        closed = wait_until(dismissed, 5, 0.5)
        details["closed_on_escape"] = bool(closed)
        if not closed:
            details["owner_id"] = owner_id
            details["screenshots"].append(self.shot("extension-after-escape" + suffix, owner_id))
        if not report or report.get("error"):
            raise CheckFailed(f"the popup's chrome.tabs.query gave no answer: {report}", details)
        viewport, content = report.get("viewport"), report.get("content")
        if not viewport or not content or min(viewport) <= 0 or any(c > v for c, v in zip(content, viewport, strict=True)):
            raise CheckFailed(f"the popup content {content} does not fit its viewport {viewport}", details)
        if not fresh:
            if report.get("at", 0) <= previous:
                raise CheckFailed("the popup did not replace the previous action's report", details)
            raise CheckFailed("the popup kept its provisional size", details)
        if report.get("count") != 1 or report.get("url") != url:
            raise CheckFailed(f"expected just the active tab {url!r}, got {report}", details)
        if report.get("title") != title:
            raise CheckFailed(f"the popup saw the active tab {report.get('title')!r}, expected {title!r}", details)
        if not closed:
            if (details.get("shell_received_escape") is False
                    and details.get("shell_popup_after_escape") is False
                    and popup_id not in details.get("windows_after_escape", [])):
                raise CheckFailed("the popup disappeared without receiving Escape", details)
            raise CheckFailed("Escape did not close the extension popup", details)
        return {"evidence": f"a {viewport[0]}x{viewport[1]} popup showed the complete fixture; its "
                            f"chrome.tabs.query saw the active tab {title!r}; Escape closed it", **details}

    def dismiss_notifications_off(self, window_id: int, details: dict) -> None:
        """The site's permission can be granted while a sheet still blocks the copy's sidebar."""
        pid = self.instance.pid
        titles = {"Notifications are off for OpenArc", f"Notifications are off for {COPY_NAME}"}

        def alert_in(candidate: int):
            state = self.cua.state(pid, candidate, max_elements=3000)
            rows = tree_rows(state)
            if not any(f"AX{role} ({title})" in text for _, text in rows
                       for role in ("Window", "Sheet") for title in titles):
                return None
            # The app's own sheet, never NotificationCenter, Settings, or a similarly labelled page button.
            text = state.get("tree_markdown", "")
            buttons = [token for token, row in rows if 'AXButton "Not Now"' in row]
            if len(buttons) != 1 or 'AXButton "Open System Settings"' not in text or "can send notifications now" not in text:
                raise CheckFailed("could not identify the copy's notifications-off sheet", details)
            return candidate, buttons[0]

        def sheet():
            # A copy without a key window shows the alert as a panel of its own, which keeps other windows waiting.
            others = [number for number in self.copy_windows() if number != window_id]
            return next(filter(None, map(alert_in, [window_id, *others])), None)

        shown = sheet()
        if shown:
            self.cua.press(pid, *shown)
            if not wait_until(lambda: not sheet(), 5, 0.25):
                raise CheckFailed("the copy's notifications-off sheet did not close", details)
            details["notifications_off"] = "dismissed with Not Now"

    def check_notification_permission(self) -> dict:
        window = self.require_window()
        tab = self.permissions_tab()
        clicked_at = time.time()
        self.instance.cli("click", "--tab", tab, "#notify")

        def prompt():
            current = self.cua.state(self.instance.pid, window["window_id"], query="site-permission",
                                     max_elements=3000)
            return find_row(current, r"browser\.site-permission\.allow")

        allow = wait_until(prompt, 10, 1)
        details = {"method": "clicks the fixture's button (Notification.requestPermission needs a gesture); "
                             "presses Allow on OpenArc's site permission prompt (browser.site-permission.allow) "
                             "in the background; the system log shows when the copy asks macOS; a macOS prompt "
                             f"naming {COPY_NAME!r} gets Allow pressed, any other prompt is left alone"}
        if not allow:
            details["screenshots"] = [self.shot("site-permission-missing", window["window_id"])]
            raise CheckFailed("OpenArc's site permission prompt did not appear within 10 s", details)
        shots = [self.shot("site-permission-prompt", window["window_id"])]
        allowed_at = time.time()
        before_allow = [r for r in self.system_log.requests(since=clicked_at - 0.5, until=allowed_at)
                        if any(marker in r["message"] for marker in LogWatch.PROMPTING)]
        self.cua.press(self.instance.pid, window["window_id"], allow[0])
        macos_prompt = self.answer_copy_notification_prompt(allowed_at, 12)
        result = self.page_value(tab, "notify", 20)
        shown = self.page_value(tab, "shown", 8, done=lambda v: v is not None) if result == "granted" else None
        time.sleep(2)
        after_allow = self.system_log.requests(since=allowed_at - 0.5)
        shots += [b["screenshot"] for b in self.banners.since(allowed_at) if b["screenshot"]]
        decision = next((r["message"] for r in reversed(after_allow) if "Authorization set for" in r["message"]),
                        None)
        details.update(requests_before_allow=before_allow, requests_after_allow=after_allow,
                       macos_prompt=macos_prompt, page_result=result, notification_shown=shown,
                       screenshots=[s for s in shots if s], banners=self.banners.since(clicked_at))
        self.dismiss_notifications_off(window["window_id"], details)
        consulted = [r for r in after_allow if "Getting notification settings" in r["message"]]
        asked = [r for r in after_allow if "Requesting authorization" in r["message"]]
        if before_allow:
            raise CheckFailed(f"the copy asked macOS before the site was allowed: {before_allow[0]['message']}",
                              details)
        if not consulted and not asked:
            raise CheckFailed("allowing the site did not make the copy turn to macOS for notification permission",
                              details)
        if result == "granted" and shown:
            return {"evidence": f"OpenArc turned to macOS only after Allow"
                                f"{' and asked for permission' if asked else ''}; "
                                f"{'the copy prompt got Allow; ' if macos_prompt else ''}the page got 'granted' "
                                f"and its notification fired onshow", **details}
        if asked:
            state = decision or ("prompt answered" if macos_prompt else "no answer")
            return {"status": "warn",
                    "evidence": f"OpenArc asked macOS only after Allow; macOS answer: {state}; the page got "
                                f"{result!r} and no notification showed", **details}
        return {"status": "warn",
                "evidence": f"OpenArc turned to macOS only after Allow (it read the notification settings) and did "
                            f"not ask, since macOS's status for {COPY_BUNDLE_ID} is not 'not determined' (turned "
                            f"off earlier, or a prompt from launch is still pending); the page got {result!r} and "
                            f"no notification showed. Turn notifications on once in System Settings > "
                            f"Notifications > {COPY_NAME} to check delivery", **details}

    def answer_copy_notification_prompt(self, since: float, timeout: float) -> dict | None:
        """Presses Allow on macOS's prompt when, and only when, it names the copy."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            for pid in run(["/usr/bin/pgrep", "-x", "NotificationCenter"], check=False).stdout.split():
                for window in self.cua.windows(int(pid)):
                    if not window.get("is_on_screen"):
                        continue
                    state = self.cua.state(int(pid), window["window_id"], max_elements=300)
                    rows = tree_rows(state)
                    if not any(COPY_NAME in text for _, text in rows):
                        continue
                    # macOS 26 shows the prompt's Allow only while the pointer hovers the banner and
                    # gives accessibility no button for it, so this finds nothing there.
                    allow = next(((token, text) for token, text in rows
                                  if re.search(r'AXButton.*"Allow"', text)), None)
                    shot = self.out_dir / "macos-notification-prompt.png"
                    self.cua.screenshot(int(pid), window["window_id"], shot)
                    if allow:
                        self.cua.press(int(pid), window["window_id"], allow[0])
                    return {"rows": [text for _, text in rows if COPY_NAME in text or "Allow" in text][:10],
                            "pressed_allow": bool(allow), "screenshot": str(shot),
                            "note": None if allow else "the banner has no Allow button in its accessibility tree "
                                                       "(macOS shows it on pointer hover only), so it is left "
                                                       "for a person"}
            time.sleep(1)
        return None

    def check_translate(self) -> dict:
        tab = self.open_tab("translate", self.server.url("german.html"))
        read = lambda: self.instance.eval(  # noqa: E731
            "(document.getElementById('heading') || {textContent: ''}).textContent.trim()", tab)
        url_before = self.instance.eval("location.href", tab)
        original = read()
        details = {"method": "`openarc command translatePage` on a German fixture (the Translate Page command); "
                             "the heading is read until it changes, then the command runs again to show the "
                             "original. Translation uses Google's translation service, so it needs the network",
                   "original": original, "target_language": "the first of macOS's preferred languages"}
        # The engine detects the page's language a moment after it loads; asked
        # before that, OpenArc waits 15 s and then opens the page in a translator site.
        time.sleep(3)
        self.instance.cli("command", "translatePage")
        translated = wait_until(lambda: (lambda text: text if text and text != original else None)(read()), 14, 1)
        details["translated"] = translated
        details["screenshots"] = [self.shot("translate-translated" if translated else "translate-missing")]
        url_translated = self.instance.eval("location.href", tab)
        if not translated:
            time.sleep(4)
            tab_url = next((t["url"] for t in self.instance.cli("tabs") if t["id"] == tab), None)
            details["tab_url_after_fallback"] = tab_url
            moved = tab_url and tab_url != url_before
            raise CheckFailed("the page was not translated in place within 14 s"
                              + (f"; OpenArc then opened it in a translator site: {tab_url}" if moved
                                 else " (Google's translation service needs the network)"), details)
        if url_translated != url_before:
            raise CheckFailed(f"the address changed to {url_translated}", details)
        # The heading changes before the engine finishes the page, and Translate Page does nothing while it is
        # still translating; the command runs again until the engine takes it.
        restored = False
        for attempt in range(1, 4):
            self.instance.cli("command", "translatePage")
            restored = wait_until(lambda: read() == original, 5, 0.5)
            if restored:
                details["restore_attempts"] = attempt
                break
        details["restored"] = bool(restored)
        if restored:
            # The original has to stay: an engine that translates the page again would only flash it.
            time.sleep(4)
            details["after_restore"] = read()
            restored = details["after_restore"] == original
        self.instance.cli("close", tab)
        if not restored:
            raise CheckFailed("running Translate Page again did not bring the original text back"
                              + (" to stay" if details["restored"] else ""), details)
        return {"evidence": f"{original!r} → {translated!r} in place at the same address; the second command "
                            f"brought the original back", **details}

    def qualify_launch_notification_check(self) -> None:
        """Chromium asks macOS only while it has no decision for the app, so a clean
        launch proves nothing once the copy's bundle id has one."""
        launch = next((r for r in self.results if r["name"] == "no-notification-request-at-launch"), None)
        later = next((r for r in self.results if r["name"] == "notification-after-site-permission"), None)
        if not launch or launch["status"] != "pass":
            return
        prompted_later = any("Sending request for permission" in r["message"]
                             for r in (later or {}).get("details", {}).get("requests_after_allow", []))
        if prompted_later:
            launch["evidence"] += "; conclusive: macOS had no decision for the copy, as the later prompt shows"
            return
        launch["status"] = "warn"
        if later is None:
            reason = "notification-after-site-permission did not run"
        elif later["status"] == "skip":
            reason = f"notification-after-site-permission was skipped ({later['evidence']})"
        else:
            reason = "no later macOS permission request was observed after allowing the site"
        launch["evidence"] += f"; not conclusive: {reason}"

    # MARK: Final checks

    def check_background(self) -> dict:
        details = {"samples": self.focus.samples, "frontmost_hits": len(self.focus.hits),
                   "method": "lsappinfo front every 0.5 s while the copy ran"}
        hits = self.focus.hits
        # Which checks were running when the copy was in front, to find the one that took focus.
        during: dict[str, int] = {}
        for hit in hits:
            name = next((r["name"] for r in self.results if r.get("_wall") and r["_wall"][0] <= hit
                         <= (r["_wall"][1] or hit)), "between checks")
            during[name] = during.get(name, 0) + 1
        if during:
            details["hits_during"] = during
        if hits:
            raise CheckFailed(f"the copy was the frontmost app in {len(hits)} of "
                              f"{self.focus.samples} samples, during {during}", details)
        return {"evidence": f"the copy was never frontmost ({self.focus.samples} samples)", **details}

    def check_stability(self) -> dict:
        alive = self.instance.alive()
        reports = new_crash_reports(self.instance.started_at, self.instance.app)
        details = {"alive": alive, "crash_reports": reports,
                   "method": "crash reports in ~/Library/Logs/DiagnosticReports newer than the launch that name "
                             "the copy's path"}
        if not alive or reports:
            raise CheckFailed(f"main process alive: {alive}; new crash reports: {reports or 'none'}", details)
        return {"evidence": "the main process is alive and no crash report names the copy", **details}


def find_identity() -> str | None:
    result = run(["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"], check=False)
    for line in result.stdout.splitlines():
        match = re.search(r'\s([0-9A-F]{40})\s+"Apple Development:', line)
        if match:
            return match.group(1)
    return None


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="script/smoke_test.sh",
        description="Launch a background copy of an OpenArc build and check that its engine works.",
        epilog=HELP_EPILOG, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("app", type=Path, help="OpenArc.app to test, e.g. .build/xcode/Build/Products/Debug/OpenArc.app")
    parser.add_argument("--out", type=Path, help="report directory (default: a new folder in $TMPDIR)")
    parser.add_argument("--expect-chrome-major", type=int, help="override the Chromium major version Chromium/VERSION pins")
    parser.add_argument("--identity", help="codesign identity for the copy (default: the first Apple Development one)")
    parser.add_argument("--no-gui", action="store_true", help="skip the checks that read windows with cua-driver")
    parser.add_argument("--allow-system-prompts", action="store_true",
                        help="open the screen-share picker even when macOS has no Screen Recording decision "
                             "for the copy; macOS then shows its prompt for a person to answer")
    parser.add_argument("--fresh-identity", action="store_true",
                        help="give the copy a new bundle id for this run, so macOS has no notification decision "
                             "for it and no-notification-request-at-launch is conclusive; the screen-share check "
                             "then skips, and macOS keeps a notification settings entry for that id")
    parser.add_argument("--keep", action="store_true", help="leave the copy running and its data in place")
    parser.add_argument("--only", action="append", metavar="CHECK",
                        help="run only this check (repeat for more), e.g. --only find-in-page")
    parser.add_argument("--wait", type=float, default=30, metavar="MINUTES",
                        help="how long to wait while a run from another checkout uses the copy (default 30)")
    parser.add_argument("--arch", choices=("native", "arm64", "x86_64"), default="native",
                        help="the architecture the copy runs as (default this Mac's); x86_64 runs a universal "
                             "build's Intel slice, under Rosetta on Apple silicon")
    parser.add_argument("--engine", choices=("chrome", "webkit", "ladybird"), default="chrome",
                        help="the engine the copy runs pages on (default chrome, which needs a build that "
                             f"carries {CHROME_ENGINE_FRAMEWORK}); webkit loads no Chromium; ladybird needs a build "
                             f"that carries {LADYBIRD_ENGINE_FRAMEWORK}")
    options = parser.parse_args()
    options.app = options.app.resolve()
    if not (options.app / "Contents" / "MacOS" / "OpenArc").exists():
        parser.error(f"{options.app} is not an OpenArc app bundle")
    if options.out is None:
        stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
        options.out = Path(tempfile.gettempdir()) / f"openarc-smoke-{stamp}"
    options.out = options.out.resolve()
    if options.engine == "chrome" and not (options.app / "Contents" / "Frameworks" / CHROME_ENGINE_FRAMEWORK).exists():
        parser.error(f"{options.app} carries no {CHROME_ENGINE_FRAMEWORK}; see docs/chrome-engine.md")
    if options.engine == "ladybird" and not (options.app / "Contents" / "Frameworks" /
                                             LADYBIRD_ENGINE_FRAMEWORK).exists():
        parser.error(f"{options.app} carries no {LADYBIRD_ENGINE_FRAMEWORK}; see docs/ladybird-engine.md")
    options.identity = options.identity or find_identity()
    if options.fresh_identity:
        global COPY_BUNDLE_ID
        COPY_BUNDLE_ID = f"{COPY_BUNDLE_ID}.r{dt.datetime.now().strftime('%m%d%H%M')}{random_token(3)}"
    # Held until this process ends; the variable keeps the file open.
    run_lock = RunLock(RUN_LOCK)
    try:
        run_lock.acquire(options.wait * 60, {
            "pid": os.getpid(), "checkout": str(ROOT), "app": str(options.app), "engine": options.engine,
            "started": dt.datetime.now().isoformat(timespec="seconds")})
    except TimeoutError as error:
        log(f"Setup failed: {error}")
        return 2
    except KeyboardInterrupt:
        return 130
    test = SmokeTest(options)
    try:
        return test.run()
    except KeyboardInterrupt:
        test.finish()
        return 130


if __name__ == "__main__":
    sys.exit(main())
