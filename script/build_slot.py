#!/usr/bin/env python3
"""One queue of heavy work for all checkouts on a machine, so several agents at once do not overload it.

    script/build_slot.py -- COMMAND          waits for a build slot, then runs the command
    script/build_slot.py --play -- COMMAND   waits for its turn to play journeys in simulators, one run at a time
    script/build_slot.py --sim UDID          starts an iOS simulator when fewer than the limit run, one start at a time
    script/build_slot.py --status            who works, who waits and which simulators run

The build scripts take a slot themselves (docs/build-slots.md). Limits, from the environment: MAC_SLOT_BUILDS (2),
MAC_SLOT_SIMS (2 booted simulators, whoever started them). The command runs under `nice -n 15`, with CARGO_BUILD_JOBS=6
unless it is set. A command inside a slot's command does not wait again. First come, first served; the kernel frees a
slot when its holder ends, however it ends. Exit status: the command's.

Starting a simulator deletes those script/mobile_ui.sh made for checkouts that are gone. A wait for one shuts down those
nobody used for MAC_SLOT_SIM_IDLE (900) seconds. It ends after MAC_SLOT_SIM_WAIT (600) seconds, and the simulator starts
anyway: threads that keep theirs running cannot block each other for good. Standard library only.
"""

from __future__ import annotations

import contextlib
import fcntl
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

LIMITS = {"build": int(os.environ.get("MAC_SLOT_BUILDS", "2")), "play": 1, "sim-start": 1}
SIMS = int(os.environ.get("MAC_SLOT_SIMS", "2"))
SIM_WAIT = float(os.environ.get("MAC_SLOT_SIM_WAIT", "600"))
SIM_IDLE = float(os.environ.get("MAC_SLOT_SIM_IDLE", "900"))
FOLDER = Path(os.environ.get("MAC_SLOT_FOLDER") or Path.home() / (
    "Library/Caches/mac-slot" if sys.platform == "darwin" else ".cache/mac-slot"))
# The slots this process is inside of, as kind:pid words.
HELD = "MAC_SLOT_HELD"
# How the simulators script/mobile_ui.sh makes are named (Core/openarc-mobile-ui/src/device.rs). Only those are ever
# shut down here, and only once the tool has noted a use of them.
OURS = "OpenArc UI "
# How often a waiting process looks, and how often it says what it waits for.
POLL = 2
REPEAT = 120


def lock(path: Path):
    """The file, open and locked, or None while another process has it. Python closes it in children, so a daemon a
    build leaves behind keeps no slot."""
    file = open(path, "a+", encoding="utf-8")
    try:
        fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        file.close()
        return None
    return file


def write(file, what: str) -> None:
    file.seek(0)
    file.truncate()
    file.write(f"pid {os.getpid()} since {time.strftime('%H:%M:%S')} in {Path.cwd().name}: {what[:160]}")
    file.flush()


def busy() -> list[str]:
    """A line for each slot taken and each process that waits."""
    lines = []
    for path in sorted(FOLDER.glob("*")):
        if path.name.startswith("."):
            continue
        try:
            file = lock(path)
            if file:
                file.close()
            else:
                name = path.name.split(".")[0]
                lines.append(f"{name}{' waits' if '.wait.' in path.name else ''}: {path.read_text(encoding='utf-8')}")
        except FileNotFoundError:
            pass
    return lines


@contextlib.contextmanager
def ticket(kind: str, what: str):
    """A place in the line for `kind`: yields whether everybody who came earlier has gone."""
    name = f"{kind}.wait.{time.time_ns():020}.{os.getpid()}"
    # Locked before it has its name, so nobody takes it for one of a process that died.
    hidden = FOLDER / f".{name}"
    file = lock(hidden)
    write(file, what)
    path = hidden.rename(FOLDER / name)

    def first() -> bool:
        for other in sorted(FOLDER.glob(f"{kind}.wait.*")):
            if other.name >= name:
                return True
            left = lock(other)
            if not left:
                return False
            other.unlink(missing_ok=True)
            left.close()
        return True

    try:
        yield first
    finally:
        path.unlink(missing_ok=True)
        file.close()


def inside(kind: str) -> bool:
    """Whether this process runs under a slot of the kind whose holder still lives."""
    for word in os.environ.get(HELD, "").split():
        held, _, pid = word.partition(":")
        if held == kind and pid.isdigit():
            with contextlib.suppress(ProcessLookupError):
                os.kill(int(pid), 0)
                return True
    return False


def wait_until(ready, what: str):
    said = None
    while not (got := ready()):
        if said is None or time.monotonic() - said > REPEAT:
            said = time.monotonic()
            print("\n  ".join([f"build_slot: waiting for {what}", *busy()]), file=sys.stderr, flush=True)
        time.sleep(POLL)
    return got


@contextlib.contextmanager
def slot(kind: str, what: str):
    """Holds a slot of the kind for the block, and tells the processes it starts through the environment."""
    if inside(kind):
        yield
        return
    FOLDER.mkdir(parents=True, exist_ok=True)
    names = [f"{kind}-{number}" for number in range(1, LIMITS[kind] + 1)] if LIMITS[kind] > 1 else [kind]
    with ticket(kind, what) as first:
        file = wait_until(lambda: first() and next(filter(None, (lock(FOLDER / name) for name in names)), None),
                          f"a {kind} slot")
    write(file, what)
    before = os.environ.get(HELD)
    os.environ[HELD] = " ".join(filter(None, [before, f"{kind}:{os.getpid()}"]))
    try:
        yield
    finally:
        if before is None:
            del os.environ[HELD]
        else:
            os.environ[HELD] = before
        file.close()


# Simulators.


def simctl(*words: str) -> subprocess.CompletedProcess:
    return subprocess.run(["xcrun", "simctl", *words], capture_output=True, text=True)


def booted() -> dict[str, str]:
    """The iOS simulators that run: their names by UDID."""
    done = simctl("list", "-j", "devices", "booted")
    if done.returncode:
        return {}
    return {device["udid"]: device["name"]
            for devices in json.loads(done.stdout)["devices"].values() for device in devices}


def used(udid: str) -> Path:
    """The file script/mobile_ui.sh touches at every use of its simulator (`note_use` in device.rs), locked while a test
    run has it."""
    return FOLDER.with_name(f"{FOLDER.name}-sims") / udid


def has_room() -> bool:
    """Whether one more simulator may start now."""
    return len(booted()) < SIMS


def note_use(udid: str) -> None:
    used(udid).parent.mkdir(parents=True, exist_ok=True)
    used(udid).touch()


def is_idle(udid: str, name: str, now: float) -> bool:
    if not name.startswith(OURS):
        return False
    try:
        if now - used(udid).stat().st_mtime < SIM_IDLE:
            return False
        file = lock(used(udid))
    except FileNotFoundError:
        return False
    if file:
        file.close()
    return file is not None


def shut_down_idle(running: dict[str, str]) -> dict[str, str]:
    """Shuts idle simulators down, their data stays; the ones that still run."""
    left = dict(running)
    for udid, name in running.items():
        if is_idle(udid, name, time.time()):
            print(f"build_slot: {name} had no use for {SIM_IDLE / 60:.0f} minutes; shutting it down", file=sys.stderr,
                  flush=True)
            simctl("shutdown", udid)
            del left[udid]
    return left


def delete_orphans() -> None:
    """Deletes the simulators of checkouts that are gone: each keeps gigabytes, and nobody else can name it."""
    for note in used("").glob("*"):
        try:
            owner = note.read_text(encoding="utf-8")
            if not owner or Path(owner).exists() or not (file := lock(note)):
                continue
        except FileNotFoundError:
            continue
        with file:
            print(f"build_slot: deleting the simulator {note.name} of {owner}, which is gone", file=sys.stderr, flush=True)
            # One that runs cannot be deleted.
            simctl("shutdown", note.name)
            simctl("delete", note.name)
            note.unlink(missing_ok=True)


def start_simulator(udid: str) -> int:
    """Boots a simulator and waits until it is up. It takes no build slot: those who have simulators need builds to be
    done with them."""
    delete_orphans()
    if udid not in booted():
        with slot("sim-start", f"simulator {udid}"):
            limit = time.monotonic() + SIM_WAIT
            wait_until(lambda: len(shut_down_idle(booted())) < SIMS or time.monotonic() > limit,
                       f"a simulator to shut down, {SIMS} at most")
            # Its last use may be long ago, and somebody else may look for idle ones while it starts.
            note_use(udid)
            done = simctl("bootstatus", udid, "-b")
    else:
        done = simctl("bootstatus", udid, "-b")
    if done.returncode:
        print((done.stderr or done.stdout).strip(), file=sys.stderr)
    else:
        note_use(udid)
    return done.returncode


# The command line.


def run(words: list[str]) -> int:
    environment = dict(os.environ)
    environment.setdefault("CARGO_BUILD_JOBS", "6")
    child = subprocess.Popen(["nice", "-n", "15", *words], env=environment)
    for number in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(number, lambda got, _: child.send_signal(got))
    status = child.wait()
    return status if status >= 0 else 128 - status


def main(words: list[str]) -> int:
    if words == ["--status"]:
        print("\n".join(busy()) or "nobody works")
        if sys.platform == "darwin":
            print(f"simulators ({SIMS} at most): {', '.join(booted().values()) or 'none'}")
        return 0
    if len(words) == 2 and words[0] == "--sim":
        return start_simulator(words[1])
    kind = "build"
    if words[:1] == ["--play"]:
        kind, words = "play", words[1:]
    # A simulator the command works in for long without script/mobile_ui.sh: it is in use until the command ends.
    udid = None
    if words[:1] == ["--using"] and len(words) > 1:
        udid, words = words[1], words[2:]
    if words[:1] != ["--"] or len(words) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    with slot(kind, " ".join(words[1:])):
        in_use = None
        if udid:
            note_use(udid)
            in_use = lock(used(udid))
        try:
            return run(words[1:])
        finally:
            if in_use:
                note_use(udid)
                in_use.close()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
