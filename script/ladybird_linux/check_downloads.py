#!/usr/bin/env python3
"""Check the packaged Ladybird host on Linux, in a private network and X display.

    python3 script/ladybird_linux/check_downloads.py ~/ladybird-linux/dist

Needs bwrap, Xvfb and libX11. Exercises the shell's JSON protocol without starting the shell.
"""

import ctypes
import hashlib
import http.server
import json
import os
import socket
import struct
import subprocess
import sys
import threading
import time
from contextlib import contextmanager
from pathlib import Path

SCRIPT = Path("/tmp/check_downloads.py")
HOST = Path("/tmp/engine/bin/openarc-ladybird")
OUTPUT = Path("/tmp/downloads")
PAGE_TAG = 2 << 40


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def namespaces():
    return [os.readlink("/proc/self/ns/" + name) for name in ("net", "pid", "mnt")]


def launch(package):
    require((package / "bin/openarc-ladybird").is_file(), "expected the packaged Linux engine")
    command = [
        "bwrap", "--die-with-parent", "--new-session", "--unshare-net", "--unshare-user", "--unshare-pid",
        "--ro-bind", "/", "/", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/dev/shm",
        "--tmpfs", "/home", "--tmpfs", "/mnt", "--tmpfs", "/run", "--tmpfs", "/tmp", "--dir", "/tmp/.X11-unix",
        "--ro-bind", package, "/tmp/engine", "--ro-bind", Path(__file__).resolve(), SCRIPT,
        "--chdir", "/tmp", "--clearenv", "--setenv", "PATH", "/usr/bin:/bin", "--setenv", "LANG", "C.UTF-8",
        "/usr/bin/python3", "-IBu", SCRIPT, "--inside", *namespaces(),
    ]
    return subprocess.run(command, timeout=120).returncode


@contextmanager
def process(*args, **options):
    child = subprocess.Popen(args, stdin=subprocess.DEVNULL, **options)
    try:
        yield child
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


@contextmanager
def display():
    with process("Xvfb", "-displayfd", "1", "-screen", "0", "900x700x24", "-nolisten", "tcp",
                 stdout=subprocess.PIPE) as xvfb:
        number = xvfb.stdout.readline().decode().strip()
        require(number.isdigit(), "Xvfb did not start")
        os.environ["DISPLAY"] = ":" + number
        x11 = ctypes.CDLL("libX11.so.6")
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XDefaultRootWindow.restype = ctypes.c_ulong
        connection = ctypes.c_void_p(x11.XOpenDisplay(None))
        require(connection.value, "could not connect to Xvfb")

        def focus():
            window, revert = ctypes.c_ulong(), ctypes.c_int()
            x11.XGetInputFocus(connection, ctypes.byref(window), ctypes.byref(revert))
            return window.value

        try:
            with socket.fromfd(x11.XConnectionNumber(connection), socket.AF_UNIX, socket.SOCK_STREAM) as peer:
                credentials = peer.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
                require(struct.unpack("3i", credentials)[0] == xvfb.pid, "unexpected X server")
            yield x11.XDefaultRootWindow(connection), focus
        finally:
            x11.XCloseDisplay(connection)


class Attachment(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        server = self.server
        if self.path == "/favicon.ico":
            return self.send_error(404)
        if self.headers.get_all("Host") != [server.authority] or self.path != "/" + server.name:
            server.unexpected = True
            return self.send_error(403)
        self.send_response(200)
        self.send_header("Content-Disposition", f'attachment; filename="{server.name}"')
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(len(server.body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(server.body[:131072])
        # Keep the transfer open until the other page has actually taken focus.
        if server.release.wait(timeout=35):
            self.wfile.write(server.body[131072:])


class Shell:
    def __init__(self, sock, stream):
        self.sock = sock
        self.stream = stream
        self.updates = []

    def send(self, command, **fields):
        self.sock.sendall((json.dumps(dict(c=command, **fields)) + "\n").encode())

    def wait(self, kind, page=None):
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            self.sock.settimeout(max(0.01, deadline - time.monotonic()))
            line = self.stream.readline()
            require(line, f"host exited while waiting for {kind}")
            event = json.loads(line)
            name = event["e"]
            require(name not in ("crashed", "message", "dialog", "permission"), f"unexpected {name}")
            if name == "focused":
                require(kind == name and event["page"] == page, "unexpected focus change")
            if name == "download":
                require(event["state"] in (0, 1), f"download failed: {event}")
                self.updates.append(event)
            if name == kind:
                return event
        raise TimeoutError(kind)

    def transfer(self, server, root, focus, private):
        source = PAGE_TAG | (3 if private else 1)
        other = source + 1
        server.name = "private.bin" if private else "regular.bin"
        server.body = hashlib.sha256(server.name.encode()).digest() * 16384
        server.release = threading.Event()
        url = f"http://{server.authority}/{server.name}"
        path = OUTPUT / server.name
        for page in (source, other):
            self.send("create", page=page, parent=root, w=400, h=300, private=private and page == source,
                      url="about:blank")
        self.send("focus", page=source, v=True)
        self.wait("focused", source)
        first = focus()
        require(first not in (0, 1, root), "source page did not take focus")
        self.send("load", page=source, url=url)
        start = self.wait("download")
        require(start["state"] == 0, "expected an active download")
        self.send("focus", page=source, v=False)
        self.send("focus", page=other, v=True)
        self.wait("focused", other)
        second = focus()
        require(second not in (0, 1, root, first), "second page did not take focus")
        server.release.set()
        while (end := self.wait("download"))["state"] == 0:
            pass
        for event in self.updates:
            require(event["page"] == source and event.get("private") is private and event["id"] == start["id"]
                    and event["url"] == url and event["path"] == str(path) and event["name"] == path.name,
                    f"expected {source=} {private=}, got {event}")
        require(all(event["state"] == 0 for event in self.updates[:-1]), "premature completion")
        require(focus() == second and not server.unexpected, "unexpected focus or HTTP request")
        require(end["received"] == len(server.body) and not path.is_symlink() and path.read_bytes() == server.body,
                f"wrong file or byte count for {path.name}")
        print(f"{path.name}: focus {first} -> {second}, {source=}, {private=}, {len(self.updates)} updates")
        self.updates.clear()


def run(outside):
    require(Path(__file__) == SCRIPT and os.geteuid() != 0 and socket.if_nameindex() == [(1, "lo")]
            and all(a != b for a, b in zip(outside, namespaces(), strict=True)), "expected private Linux namespaces")
    require(all(os.statvfs(path).f_flag & os.ST_RDONLY for path in (SCRIPT, HOST)), "expected read-only inputs")
    require(subprocess.check_output(["stat", "-fc", "%T", "/tmp"]).strip() == b"tmpfs", "expected disposable /tmp")
    os.umask(0o077)
    for directory in (OUTPUT, Path("/tmp/home"), Path("/tmp/runtime"), Path("/tmp/profile")):
        directory.mkdir()
    os.environ.update(HOME="/tmp/home", XDG_RUNTIME_DIR="/tmp/runtime")
    print("Host SHA256", hashlib.sha256(HOST.read_bytes()).hexdigest())
    with display() as (root, focus), http.server.ThreadingHTTPServer(("127.0.0.1", 0), Attachment) as server:
        server.authority = f"127.0.0.1:{server.server_port}"
        server.unexpected = False
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            sock, child = socket.socketpair()
            fd = child.fileno()
            with sock, child, sock.makefile("rb") as stream, process(
                HOST, f"--openarc-fd={fd}", "--openarc-data=/tmp/profile", pass_fds=[fd], stdout=sys.stderr
            ) as host:
                child.close()
                shell = Shell(sock, stream)
                print("Ladybird", shell.wait("ready")["version"])
                shell.send("download_dir", path=str(OUTPUT))
                for private in (False, True):
                    shell.transfer(server, root, focus, private)
                shell.send("quit")
                require(host.wait(timeout=10) == 0, "unclean host shutdown")
        finally:
            server.shutdown()
            thread.join()
    require(sorted(p.name for p in OUTPUT.iterdir()) == ["private.bin", "regular.bin"], "unexpected output files")
    print("PASS 2/2")


if __name__ == "__main__":
    if sys.platform == "linux" and len(sys.argv) == 5 and sys.argv[1] == "--inside":
        run(sys.argv[2:])
    elif sys.platform == "linux" and len(sys.argv) == 2:
        raise SystemExit(launch(Path(sys.argv[1]).resolve()))
    else:
        raise SystemExit(__doc__)
