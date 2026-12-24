"""The desktop checks' helper on a Linux host, sent to it as source over one SSH connection and kept for the run
(`checks.Connection`): a connection of its own per command costs more than most of the commands.

A request is a JSON line, and so is its answer:

  {"run": COMMAND, "timeout": S}                       a shell command: {"code", "out", "err"}
  {"still": S, "most": S, "display": D}                waits until the display's picture stays the same: {"still": bool}
  {"grab": NAME, "still", "most", "display"}           the same, and keeps the last frame as NAME, written meanwhile
  {"pictures": [NAME, ...]}                            the pictures kept, once written: {"pictures": {NAME: SHA-256}}
  {"folder": true}                                     where they are: {"folder": PATH}
"""

import concurrent.futures
import ctypes
import ctypes.util
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib

# How long apart two looks at the display are.
PACE = 0.04


class XImage(ctypes.Structure):
    """The start of Xlib's XImage, as far as the pixels need it."""
    _fields_ = [("width", ctypes.c_int), ("height", ctypes.c_int), ("xoffset", ctypes.c_int), ("format", ctypes.c_int),
                ("data", ctypes.c_void_p), ("byte_order", ctypes.c_int), ("bitmap_unit", ctypes.c_int),
                ("bitmap_bit_order", ctypes.c_int), ("bitmap_pad", ctypes.c_int), ("depth", ctypes.c_int),
                ("bytes_per_line", ctypes.c_int), ("bits_per_pixel", ctypes.c_int)]


class Screen:
    """An X display's whole picture, read over one connection."""

    def __init__(self, name):
        x11 = self.x11 = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        x11.XDefaultRootWindow.restype = ctypes.c_ulong
        for call in (x11.XDefaultRootWindow, x11.XDefaultScreen):
            call.argtypes = [ctypes.c_void_p]
        for call in (x11.XDisplayWidth, x11.XDisplayHeight):
            call.argtypes = [ctypes.c_void_p, ctypes.c_int]
        x11.XGetImage.restype = ctypes.POINTER(XImage)
        x11.XGetImage.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint,
                                  ctypes.c_uint, ctypes.c_ulong, ctypes.c_int]
        x11.XFree.argtypes = [ctypes.c_void_p]
        self.display = x11.XOpenDisplay(name.encode())
        if not self.display:
            raise RuntimeError(f"cannot open the display {name}")
        screen = x11.XDefaultScreen(self.display)
        self.size = x11.XDisplayWidth(self.display, screen), x11.XDisplayHeight(self.display, screen)
        self.root = x11.XDefaultRootWindow(self.display)

    def frame(self):
        """The pixels, four bytes each: blue, green, red and an unused one."""
        width, height = self.size
        # Every plane, as pixels (ZPixmap).
        image = self.x11.XGetImage(self.display, self.root, 0, 0, width, height, 0xFFFFFFFF, 2)
        if not image:
            raise RuntimeError("the display gave no picture")
        try:
            header = image.contents
            if header.bits_per_pixel != 32 or header.bytes_per_line != width * 4 or header.byte_order != 0:
                raise RuntimeError("expected a 24-bit display")
            return ctypes.string_at(header.data, width * 4 * height)
        finally:
            self.x11.XFree(image.contents.data)
            self.x11.XFree(ctypes.cast(image, ctypes.c_void_p))


def png(frame, width, height):
    colors = bytearray(width * height * 3)
    for channel in range(3):
        colors[channel::3] = frame[2 - channel::4]
    row = width * 3
    rows = b"".join(b"\0" + colors[start:start + row] for start in range(0, len(colors), row))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


def settled(look, still, most, pace=PACE):
    """The last of `look`'s frames once they stay the same for `still` seconds, and whether they did within `most`."""
    start = changed = time.monotonic()
    frame = look()
    while True:
        now = time.monotonic()
        if now - changed >= still:
            return frame, True
        if now - start >= most:
            return frame, False
        time.sleep(pace)
        looked = time.monotonic()
        latest = look()
        if latest != frame:
            frame, changed = latest, looked


class Host:
    def __init__(self):
        self.screens = {}
        self.folder = tempfile.mkdtemp(prefix="openarc-check-")
        self.writers = concurrent.futures.ThreadPoolExecutor(2)
        self.pictures = {}

    def screen(self, name):
        if name not in self.screens:
            self.screens[name] = Screen(name)
        return self.screens[name]

    def write(self, name, frame, size):
        data = png(frame, *size)
        with open(os.path.join(self.folder, f"{name}.png"), "wb") as file:
            file.write(data)
        return hashlib.sha256(data).hexdigest()

    def answer(self, request):
        if "run" in request:
            try:
                result = subprocess.run(["bash", "-c", request["run"]], stdin=subprocess.DEVNULL, capture_output=True,
                                        timeout=request["timeout"])
            except subprocess.TimeoutExpired:
                return {"code": 124, "out": "", "err": "timed out"}
            return {"code": result.returncode, "out": result.stdout.decode(errors="replace"),
                    "err": result.stderr.decode(errors="replace")}
        if "folder" in request:
            return {"folder": self.folder}
        if "pictures" in request:
            return {"pictures": {name: self.pictures[name].result() for name in request["pictures"]
                                 if name in self.pictures}}
        screen = self.screen(request["display"])
        frame, still = settled(screen.frame, request["still"], request["most"])
        if "grab" in request:
            name = request["grab"]
            # The frame is taken; writing it does not hold up the next step.
            self.pictures[name] = self.writers.submit(self.write, name, frame, screen.size)
        return {"still": still}

    def close(self):
        self.writers.shutdown()
        shutil.rmtree(self.folder, ignore_errors=True)


def serve(requests, replies):
    host = Host()
    try:
        for line in requests:
            try:
                reply = host.answer(json.loads(line))
            except Exception as error:  # noqa: BLE001 - the check reports it with the step
                reply = {"error": f"{type(error).__name__}: {error}"}
            print(json.dumps(reply), file=replies, flush=True)
    finally:
        host.close()


if __name__ == "__main__":
    serve(sys.stdin, sys.stdout)
