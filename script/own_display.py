"""A virtual display for a check's copy of the app on the Mac, so that its windows, menus and panels never show on
the person's screens (`gpui_shell/parity/display.m`). The parity run makes its lanes' displays with the same tool.

  python3 script/own_display.py APP PID

makes the display for a shell script (`script/gpui_shell.sh run`) and prints its id for `OPENARC_PARITY_DISPLAY`. It
lasts while the process PID or a copy started from the bundle APP runs."""

from __future__ import annotations

import contextlib
import fcntl
import hashlib
import os
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SOURCE = Path(__file__).resolve().parent / "gpui_shell" / "parity" / "display.m"
WORK = Path(os.environ.get("OPENARC_PARITY_WORK") or Path.home() / "Library" / "Caches" / "OpenArcParity")
LOCK = Path.home() / "Library" / "Caches" / "OpenArcParityRun.lock"
# The display's helper ends when its input does: when the copy's bundle is gone, or the check has ended and the copy
# with it. A copy left running (--keep) keeps its display.
HOLD = ('while [ -d "$COPY_APP" ] && { kill -0 "$CHECK_PID" 2>/dev/null || '
        'pgrep -f "^$COPY_APP/Contents/MacOS/" >/dev/null; }; do sleep 0.5; done | "$DISPLAY_TOOL" "$COPY_FOLDER"')


def build_tool(log=print) -> Path:
    """The compiled helper, by its source's contents: checkouts share the folder."""
    folder = WORK / "bin"
    folder.mkdir(parents=True, exist_ok=True)
    binary, stamp = folder / "display", folder / "display.source-sha256"
    digest = hashlib.sha256(SOURCE.read_bytes()).hexdigest()
    if (not binary.exists() or not stamp.exists() or stamp.read_text().strip() != digest
            or binary.stat().st_mtime_ns > stamp.stat().st_mtime_ns):
        log("Compiling display …")
        env = dict(os.environ, DEVELOPER_DIR=os.environ.get(
            "DEVELOPER_DIR", "/Applications/Xcode-27.2.0.app/Contents/Developer"))
        subprocess.run(["/usr/bin/xcrun", "clang", "-O2", "-fobjc-arc", "-framework", "AppKit", "-framework",
                        "ApplicationServices", "-framework", "CoreGraphics", "-o", str(binary), str(SOURCE)],
                       check=True, timeout=600, env=env)
        stamp.write_text(digest)
    return binary


@contextlib.contextmanager
def only_run(log=print, holder: str = ""):
    """One run with displays of its own at a time on the Mac, whichever checkout it comes from: displays coming or
    going move the windows of every other copy, some of them onto the person's own. Another run waits for this one."""
    with LOCK.open("a+") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            lock.seek(0)
            log(f"Another run is playing ({lock.read().strip()}): waiting for it to end")
            fcntl.flock(lock, fcntl.LOCK_EX)
        lock.truncate(0)
        lock.write(f"{holder or f'pid {os.getpid()}'} of {SOURCE.parents[3]}, since {time.strftime('%H:%M')}")
        lock.flush()
        yield lock


class OwnDisplay:
    """The display of the copy at `app`, for as long as the copy's bundle is there or `close` is called. `check` is the
    process that starts the copy, this one by default; `holder` names it to a run that waits."""

    def __init__(self, app: Path, log=print, check: int | None = None, holder: str = ""):
        tool = build_tool(log)
        app = app.resolve()
        with only_run(log, holder) as lock, tempfile.TemporaryFile("w+") as said:
            # The helper keeps the lock with its copy of the descriptor.
            self.process = subprocess.Popen(
                ["/bin/sh", "-c", HOLD], stdin=subprocess.DEVNULL, stdout=said, stderr=said, start_new_session=True,
                pass_fds=[lock.fileno()],
                env=dict(os.environ, COPY_APP=str(app), COPY_FOLDER=f"{app.parent}/",
                         CHECK_PID=str(check or os.getpid()), DISPLAY_TOOL=str(tool)))
            deadline = time.monotonic() + 20
            while True:
                said.seek(0)
                words = said.readline().split()
                if len(words) == 7 and words[0] == "display":
                    self.display_id = int(words[2])
                    return
                if self.process.poll() is not None or time.monotonic() > deadline:
                    said.seek(0)
                    problem = said.read().strip()
                    self.close()
                    raise RuntimeError(f"no virtual display: {problem}")
                time.sleep(0.1)

    def close(self) -> None:
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.killpg(self.process.pid, signal.SIGTERM)
        with contextlib.suppress(subprocess.TimeoutExpired):
            self.process.wait(timeout=5)


def main() -> int:
    if len(sys.argv) != 3 or not sys.argv[2].isdigit():
        print(__doc__, file=sys.stderr)
        return 2

    def log(message: str) -> None:
        print(message, file=sys.stderr, flush=True)

    app, check = Path(sys.argv[1]), int(sys.argv[2])
    try:
        display = OwnDisplay(app, log, check, holder=f"the copy {app.name}")
    except (RuntimeError, OSError, subprocess.SubprocessError) as problem:
        log(f"error: {problem}")
        return 1
    print(display.display_id)
    return 0


if __name__ == "__main__":
    sys.exit(main())
