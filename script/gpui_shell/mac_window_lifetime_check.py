"""Check that closing a window releases only its own documents in an isolated Mac smoke copy."""

import argparse
import http.server
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import sys
import threading
import time

from checks import SIDE_PANEL_EXTENSION, SIDE_PANEL_ID

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import smoke_test as smoke


class Documents(http.server.ThreadingHTTPServer):
    """A renderer can outlive several pages. Count a separate open stream per document instead."""

    def __init__(self):
        self.lock = threading.Lock()
        self.streams = {}
        self.serial = 0
        self.prefix = f"/{secrets.token_hex(16)}/"
        super().__init__(("127.0.0.1", 0), Handler)
        self.site = f"http://127.0.0.1:{self.server_port}{self.prefix}"

    def live(self):
        with self.lock:
            return dict(self.streams)


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        server = self.server
        kind = self.path.removeprefix(server.prefix)
        if self.path == server.prefix + "owner":
            body = b'<title>Owner</title><script>window.stream = new EventSource("tab")</script>'
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if not self.path.startswith(server.prefix) or kind not in ("tab", "panel"):
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Access-Control-Allow-Origin", "chrome-extension://" + SIDE_PANEL_ID)
        self.end_headers()
        with server.lock:
            server.serial += 1
            number = server.serial
            server.streams[number] = kind
        try:
            self.connection.settimeout(0.25)
            while True:
                self.wfile.write(b"data: open\n\n")
                self.wfile.flush()
                try:
                    if not self.connection.recv(1):
                        break
                except socket.timeout:
                    pass
        except OSError:
            pass
        finally:
            with server.lock:
                del server.streams[number]


def exercise(instance, server):
    def require(ok, step):
        if not ok:
            raise RuntimeError(f"{step}, live streams {server.live()}")

    def command(line):
        result = instance.control(line)
        require(result == "ok", f"{line} returned {result}")

    def panel():
        before = server.live()
        require(smoke.wait_until(lambda: instance.control(f"open-extension {SIDE_PANEL_ID}") == "ok", 6),
                "extension unavailable")
        require(smoke.wait_until(lambda: len(server.live()) > len(before), 10), "panel did not load")
        opened = server.live()
        require(before.items() < opened.items() and len(opened) == len(before) + 1
                and opened[max(opened)] == "panel", "a different document changed")

    instance.cli("open", server.site + "owner")
    require(smoke.wait_until(lambda: list(server.live().values()) == ["tab"], 12), "tab did not load")
    if instance.engine == "chrome":
        panel()
        original = server.live()
        for number in range(3):
            command("action openarc::NewWindow")
            require(smoke.wait_until(lambda: "1 front additional" in instance.control("windows"), 5),
                    "no additional window")
            panel()
            command("action openarc::CloseWindow")
            require(smoke.wait_until(lambda: server.live() == original, 6), "wrong surviving documents")
            windows = instance.control("windows")
            require(windows.startswith("0 front first ") and "; " not in windows, "owner did not survive")
            print(f"cycle {number + 1}: {server.live()}")
    command("settings general")
    command("action openarc::CloseWindow")
    require(smoke.wait_until(lambda: not server.live(), 6), "last browser left documents behind")
    # A crash, quit or reconnect must not pass as successful disposal.
    for _ in range(2):
        time.sleep(0.5)
        require(instance.control("windows") == "error: the window is gone" and instance.alive()
                and not server.live(), "expected only Settings")
    print("no documents left with Settings open")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--engine", choices=("chrome", "webkit"), default="chrome")
    args = parser.parse_args()
    app = args.app.resolve(strict=True)
    report = args.output.resolve()
    report.mkdir(parents=True)
    lock = smoke.RunLock(smoke.RUN_LOCK)
    lock.acquire(20, {"pid": os.getpid(), "test": "window-lifetime"})
    with Documents() as server:
        extension = shutil.copytree(SIDE_PANEL_EXTENSION, report / "extension")
        manifest = extension / "manifest.json"
        content = json.loads(manifest.read_text())
        content["host_permissions"] = ["http://127.0.0.1/*"]
        manifest.write_text(json.dumps(content))
        with (extension / "panel.html").open("a") as html:
            html.write('<script src="live.js"></script>')
        (extension / "live.js").write_text(f'window.stream = new EventSource("{server.site}panel");')
        instance = smoke.Instance(app, report, None, extension, args.engine)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            instance.prepare({})
            instance.launch()
            instance.wait_ready()
            exercise(instance, server)
        finally:
            instance.stop()
            instance.clean()
            server.shutdown()


if __name__ == "__main__":
    main()
