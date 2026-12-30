"""The steps of `linux_wayland_extensions_check.py`, on the Linux host: LAYOUT WORK TOOLS SCALE, folders under the home
folder. A dialog has to be in the compositor's picture, take the keyboard (Escape refuses) and the pointer (its button
accepts): before `dialogs-over-page.patch` Chrome drew it where nothing showed it and the page waited forever."""

import contextlib
import functools
import http.server
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path

HOME = Path.home()
LAYOUT, WORK, TOOLS = ((HOME / path).resolve() for path in sys.argv[1:4])
SCALE = float(sys.argv[4])
RUN = WORK / sys.argv[4]
# In the output's own units; the pictures and the pointer have SCALE pixels to each.
WIDTH, HEIGHT = 1440, 920
SUFFIX = f"wayland-extensions-{os.getpid()}"
# Longer than a passing run needs, so a stuck one ends by itself.
LIMIT = 120


class Pointer:
    """A mouse of the check's own (zwlr_virtual_pointer_manager_v1), over the plain protocol. It stays connected: without
    any pointer device the compositor offers applications no pointer at all."""

    BUTTON_LEFT = 0x110

    def __init__(self, path: Path) -> None:
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(10)
        self.socket.connect(str(path))
        self.send(1, 1, struct.pack("<I", 2))  # wl_display.get_registry
        self.send(1, 0, struct.pack("<I", 3))  # wl_display.sync
        name, number = b"zwlr_virtual_pointer_manager_v1\0", self.globals()["zwlr_virtual_pointer_manager_v1"]
        self.send(2, 0, struct.pack("<II", number, len(name)) + name + b"\0" * (-len(name) % 4) + struct.pack("<II", 1, 4))
        self.send(4, 0, struct.pack("<II", 0, 5))  # create_virtual_pointer for any seat

    def send(self, target: int, opcode: int, body: bytes = b"") -> None:
        self.socket.sendall(struct.pack("<II", target, (8 + len(body)) << 16 | opcode) + body)

    def globals(self) -> dict[str, int]:
        found, data = {}, b""
        while True:
            data += self.socket.recv(65536)
            while len(data) >= 8:
                target, head = struct.unpack("<II", data[:8])
                size = head >> 16
                if len(data) < size:
                    break
                body, data = data[8:size], data[size:]
                if target == 2 and head & 0xffff == 0:
                    number, length = struct.unpack("<II", body[:8])
                    found[body[8:7 + length].decode()] = number
                elif target == 3:
                    return found

    @staticmethod
    def now() -> int:
        return int(time.monotonic() * 1000) & 0xffffffff

    def move(self, x: float, y: float) -> None:
        self.send(5, 1, struct.pack("<IIIII", self.now(), round(x), round(y), WIDTH, HEIGHT))
        self.send(5, 4)
        time.sleep(0.15)

    def click(self, x: float, y: float) -> None:
        self.move(x, y)
        for down in (1, 0):
            self.send(5, 2, struct.pack("<III", self.now(), self.BUTTON_LEFT, down))
            self.send(5, 4)
            time.sleep(0.08)


def wait(condition, seconds: float, what: str):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if value := condition():
            return value
        time.sleep(0.1)
    raise RuntimeError(f"no {what} in {seconds:.0f} s")


class Session:
    def __init__(self) -> None:
        shutil.rmtree(RUN, ignore_errors=True)
        for folder in ("data", "runtime", "config", "cache", "home", "pictures"):
            (RUN / folder).mkdir(mode=0o700, parents=True)
        (RUN / "data/Preferences").write_text(
            "browser.settings.onboardingCompleted\tflag\t1\nBrowserChromiumEngine\ttext\tchrome\n"
            # The pages open in tabs, not in small windows.
            "browser.settings.littleArcEnabled\tflag\t0\n")
        # A bus with no services but the check's own file portal: the machine's keyring would ask for a password over
        # the page.
        (RUN / "bus.conf").write_text(
            "<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context='default'>"
            "<allow send_destination='*' eavesdrop='true'/><allow eavesdrop='true'/><allow own='*'/></policy></busconfig>")
        (RUN / "sway.config").write_text(
            f"output * mode {round(WIDTH * SCALE)}x{round(HEIGHT * SCALE)}\noutput * scale {SCALE}\n"
            "default_border none\nxwayland disable\n")
        self.environment = {name: value for name, value in os.environ.items() if name not in (
            "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY", "SWAYSOCK", "DBUS_SESSION_BUS_ADDRESS", "XDG_CURRENT_DESKTOP")}
        self.environment.update(
            HOME=str(RUN / "home"), OPENARC_DATA_DIR=str(RUN / "data"), XDG_DATA_HOME=str(RUN / "data"),
            XDG_CONFIG_HOME=str(RUN / "config"), XDG_CACHE_HOME=str(RUN / "cache"), XDG_RUNTIME_DIR=str(RUN / "runtime"),
            OPENARC_SHELL_CONTROL=str(RUN / "control"), NODEVICE_SELECT="1", PULSE_SERVER="unix:/nonexistent",
            WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1",
            PATH=f"{TOOLS}/bin:{os.environ['PATH']}", LD_LIBRARY_PATH=f"{TOOLS}/lib/x86_64-linux-gnu")
        self.processes: list[subprocess.Popen] = []
        self.commands = 0
        # The pages: a stand-in for the Chrome Web Store. A host of its own, since extensions run no scripts there.
        class Pages(http.server.SimpleHTTPRequestHandler):
            def log_message(self, *_) -> None:
                pass

        handler = functools.partial(Pages, directory=str(WORK))
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.store = f"http://openarc-store.localhost:{self.server.server_address[1]}"
        self.site = f"http://127.0.0.1:{self.server.server_address[1]}"

    def spawn(self, *command: str, log: str, cwd: Path = RUN) -> subprocess.Popen:
        with open(RUN / log, "ab") as output:
            process = subprocess.Popen(command, env=self.environment, cwd=cwd, stdin=subprocess.DEVNULL, stdout=output,
                                       stderr=subprocess.STDOUT, start_new_session=True)
        self.processes.append(process)
        return process

    def start(self) -> None:
        runtime = RUN / "runtime"
        self.spawn("sway", "-c", str(RUN / "sway.config"), log="sway.log")
        display = wait(lambda: next((path for path in runtime.glob("wayland-*") if path.suffix != ".lock"), None), 10,
                       "compositor")
        self.environment["WAYLAND_DISPLAY"] = display.name
        self.pointer = Pointer(display)
        (RUN / "kept.txt").write_text("kept")
        self.spawn("dbus-run-session", f"--config-file={RUN}/bus.conf", "--",
                   "sh", "-c", 'python3 "$1" "$2" & shift 2; exec "$@"', "sh", str(WORK / "file_portal.py"), str(RUN / "kept.txt"),
                   "./openarc", "--no-activate",
                   "--openarc-engine=chrome", f"--runtime-suffix={SUFFIX}", f"--load-extension={WORK}/extension",
                   f"--apps-gallery-url={self.store}/", log="openarc.log", cwd=LAYOUT)
        wait((RUN / "control.out").exists, 40, "window")
        listed = wait(lambda: next((line for line in self.command("extensions").splitlines() if "OpenArc Smoke Test" in line),
                                   None), 20, "extension")
        self.extension = f"chrome-extension://{listed.split()[0]}"

    def stop(self) -> None:
        # Chrome's processes have sessions of their own and end with the browser.
        for number in (signal.SIGTERM, signal.SIGKILL):
            for process in reversed(self.processes):
                try:
                    os.killpg(process.pid, number)
                except ProcessLookupError:
                    pass
            subprocess.run(["pkill", f"-{number}", "-f", f"runtime-suffix={SUFFIX}( |$)"], check=False)
            time.sleep(1)
        self.server.shutdown()

    def command(self, line: str) -> str:
        self.commands += 1
        with open(RUN / "control", "a") as control:
            control.write(line + "\n")

        def answer():
            text = (RUN / "control.out").read_text()
            found = re.search(rf"(?ms)^{self.commands} (.*?)(?=^\d+ |\Z)", text)
            return [found.group(1).strip()] if found and text.endswith("\n") else None
        return wait(answer, 15, f"answer to {line}")[0]

    def shown(self) -> str:
        return json.loads(self.command("state")).get("shown") or ""

    def open(self, url: str, title: str) -> None:
        subprocess.run([str(LAYOUT / "openarc"), f"--runtime-suffix={SUFFIX}", url], env=self.environment, cwd=LAYOUT,
                       capture_output=True, timeout=20, check=False)
        wait(lambda: self.shown() == title, 15, f"page {title!r}")
        time.sleep(0.5)

    def key(self, name: str) -> None:
        subprocess.run(["wtype", "-s", "80", "-k", name, "-s", "40"], env=self.environment, check=True, timeout=10)

    def picture(self, name: str) -> list[bytes]:
        """The screen's rows, three bytes a pixel."""
        subprocess.run(["grim", str(RUN / "pictures" / f"{name}.png")], env=self.environment, check=True, timeout=10)
        raw = subprocess.run(["grim", "-t", "ppm", "-"], env=self.environment, check=True, timeout=10,
                             capture_output=True).stdout
        _, size, _, pixels = raw.split(b"\n", 3)
        row = int(size.split()[0]) * 3
        return [pixels[start:start + row] for start in range(0, len(pixels), row)]


def dialog(before: list[bytes], after: list[bytes]) -> tuple[float, float, float, float] | None:
    """Where a dialog stands over the page: left, top, right and bottom in the output's units, None without one."""
    # Right of the sidebar and under the page's own bar, whose titles change with the page's.
    left, top = round(240 * SCALE) * 3, round(60 * SCALE)
    # A dialog changes most of a row; the page's text, drawn anew at a fractional scale, a few pixels.
    wide = 200 * SCALE
    rows, edges = [], []
    for y in range(top, len(before), 2):
        if before[y][left:] == after[y][left:]:
            continue
        columns = [x // 3 for x in range(left, len(before[y]), 3) if before[y][x:x + 3] != after[y][x:x + 3]]
        if len(columns) >= wide:
            # One block of rows: an edge between two colors of the page can move by a pixel too.
            if rows and y - rows[-1] > 10 * SCALE:
                break
            rows.append(y)
            edges += [columns[0], columns[-1]]
    if not rows or rows[-1] - rows[0] < 80 * SCALE:
        return None
    return min(edges) / SCALE, rows[0] / SCALE, max(edges) / SCALE, rows[-1] / SCALE


def play(session: Session) -> list[str]:
    problems = []
    dialogs = f"{session.extension}/dialogs.html"
    for name, url, ready, at, asked, refused, accepted in (
            ("install", f"{session.store}/extension-store.html", "Store ready", 0.8, "Install asked",
             "Install refused user_cancelled", "Install accepted"),
            ("permission", dialogs, "Dialogs ready", 0.45, "Permission asked", "Permission refused", "Permission granted"),
            # Last: the extension goes with it, and its page.
            ("removal", dialogs, "Dialogs ready", 0.8, "Removal asked", "Removal refused", None)):
        try:
            session.open(url, ready)
            button = WIDTH * 0.3, HEIGHT * at
            # The pictures have the pointer in them: it rests where it presses.
            session.pointer.move(*button)
            before = session.picture(f"{name}-page")

            def ask(picture: str) -> tuple[float, float, float, float]:
                session.pointer.click(*button)
                wait(lambda: session.shown() == asked, 5, f"title {asked!r}")
                # Chrome takes no answer in the dialog's first half second.
                time.sleep(1)
                if not (box := dialog(before, session.picture(picture))):
                    raise RuntimeError("no dialog over the page")
                return box

            ask(f"{name}-asked")
            session.key("Escape")
            wait(lambda: session.shown() == refused, 5, f"answer to Escape: the title is {session.shown()!r}, not {refused!r}")
            time.sleep(0.5)
            if left := dialog(before, session.picture(f"{name}-refused")):
                raise RuntimeError(f"the dialog's picture stayed at {left}")
            box = ask(f"{name}-asked-again")
            session.pointer.click(box[2] - 50, box[3] - 38)
            if accepted:
                wait(lambda: session.shown() == accepted, 5, f"answer to the button: the title is not {accepted!r}")
            else:
                wait(lambda: "OpenArc Smoke Test" not in session.command("extensions"), 5, "removal of the extension")
            print(f"{SCALE:g}x {name}: passed", flush=True)
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            problems.append(f"{name}: {error}")
            with contextlib.suppress(OSError, subprocess.SubprocessError):
                session.picture(f"{name}-failed")
            print(f"{SCALE:g}x {name}: FAILED, {error}", flush=True)
    return problems


def ask(session: Session, step: str, height: float, asked: str) -> tuple[list[bytes], tuple[float, float, float, float]]:
    """Presses the shown page at `height` of the window: Chrome's dialog has to stand over the page. Gives the picture
    without the dialog, and the dialog's place."""
    button = WIDTH * 0.3, HEIGHT * height
    session.pointer.move(*button)
    before = session.picture(f"{step}-page")
    session.pointer.click(*button)
    # Chrome takes no answer in the dialog's first half second.
    time.sleep(1.2)
    box = dialog(before, session.picture(f"{step}-asked"))
    if (title := session.shown()) != asked:
        raise RuntimeError(f"no dialog: the title is {title!r}, not {asked!r}")
    if not box:
        raise RuntimeError("no dialog over the page")
    return before, box


def refuse(session: Session, step: str, height: float, asked: str, refused: str) -> None:
    """Asks as above; Escape has to answer the dialog."""
    before, _ = ask(session, step, height, asked)
    session.key("Escape")
    wait(lambda: session.shown() == refused, 5, f"title {refused!r} after Escape")
    time.sleep(0.5)
    if left := dialog(before, session.picture(f"{step}-refused")):
        raise RuntimeError(f"the dialog's picture stayed at {left}")


def play_prompts(session: Session) -> list[str]:
    """The questions Chrome hangs on its own address bar and asks only for its window's active tab: its pickers of
    devices, for a site and for an extension's page, and whether a site may have a file the person chose before."""
    def device(url: str, at: int, name: str, error: str):
        def run(step: str) -> None:
            session.open(url, "Devices ready")
            refuse(session, step, 0.07 + 0.93 * (at / 4 + 0.15), f"{name} asked", f"{name} refused {error}")
        return run

    def kept_file(step: str) -> None:
        # A site of its own: Chrome keeps the file for a site while any of its tabs is open.
        page = f"{session.site.replace('127.0.0.1', 'openarc-files.localhost')}/files.html"
        session.open(page, "Files ready")

        def choose() -> None:
            session.pointer.click(WIDTH * 0.3, HEIGHT * 0.3)
            wait(lambda: session.shown() == "File kept kept.txt", 10, "file from the portal")
        choose()
        # The plain question. From its answer on Chrome keeps what the site has for the next visit: the leave to write,
        # and the file itself once it is chosen again.
        _, box = ask(session, f"{step}-first", 0.8, "Access asked")
        session.pointer.click(box[2] - 50, box[3] - 38)
        wait(lambda: session.shown() == "Access granted", 5, "answer to Allow")
        choose()
        # The site's next visit.
        session.command("action openarc::CloseTab")
        wait(lambda: not session.shown().startswith("File kept"), 5, "closed tab")
        time.sleep(1)
        session.open(page, "Files ready")
        refuse(session, step, 0.8, "Access asked", "Access prompt")

    # Web Bluetooth is off in Chrome on Linux.
    names = (("USB", "NotFoundError"), ("Serial", "NotFoundError"), ("HID", "none"))
    steps = {f"{place}-{name.lower()}": device(f"{address}/devices.html", at, name, error)
             for place, address in (("site", session.site), ("extension", session.extension))
             for at, (name, error) in enumerate(names)}
    problems = []
    for step, run in {**steps, "kept-file": kept_file}.items():
        try:
            run(step)
            print(f"{SCALE:g}x {step}: passed", flush=True)
        except (RuntimeError, OSError, subprocess.SubprocessError) as error:
            problems.append(f"{step}: {error}")
            with contextlib.suppress(OSError, subprocess.SubprocessError):
                session.picture(f"{step}-failed")
            print(f"{SCALE:g}x {step}: FAILED, {error}", flush=True)
    return problems


def late(*_) -> None:
    raise RuntimeError(f"the run took over {LIMIT} s")


def main() -> int:
    signal.signal(signal.SIGALRM, late)
    signal.alarm(LIMIT)
    session = Session()
    try:
        session.start()
        # The extension's own dialogs last: it goes with them.
        return 1 if play_prompts(session) + play(session) else 0
    except RuntimeError as error:
        print(f"{SCALE:g}x: FAILED, {error}", flush=True)
        return 1
    finally:
        signal.alarm(0)
        session.stop()


if __name__ == "__main__":
    sys.exit(main())
