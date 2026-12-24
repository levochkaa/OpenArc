"""Sent to the Linux host on stdin. Only a matching run can signal its processes."""

import os
import re
import select
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path.home() / "openarc-desktop"
LOCK = ROOT / ".linux-check"
PROC = Path("/proc")
# Restrict reads of environ to plausible helpers and shell processes of this user.
BROWSER = rf"({re.escape(str(ROOT))}/linux/(chrome-engine/chrome|openarc)|\./openarc)"
# The chat worker starts its own MCP server and can keep the browser's pipes open after shutdown.
CHAT_WORKER = rf"{re.escape(str(ROOT))}/[^ /]+/chat/ChatAgent/pi-[0-9.]+/pi/pi"
SERVICES = (rf"(python3 (-m http.server|auth_server.py|{re.escape(str(ROOT))}/chat_stub.py)"
            r"|([^ ]*/)?(dbus-daemon|dbus-monitor|ibus-daemon|oo7-daemon))")
CURSOR = r"dbus-monitor --address unix:path=/tmp/openarc-parity-ibus(-[0-9]+)?"


def matching(pattern):
    found = subprocess.run(["pgrep", "-u", str(os.getuid()), "-f", "--", f"^{pattern}( |$)"],
                           capture_output=True, text=True)
    if found.returncode not in (0, 1):
        raise SystemExit("cannot enumerate test processes")
    return [int(pid) for pid in found.stdout.split()]


def marked(pid, marker):
    return marker.encode() in (PROC / str(pid) / "environ").read_bytes().split(b"\0")


def display(number, create):
    """Share the persistent test Xvfb only. A display number alone does not identify its owner."""
    if not re.fullmatch(r":[1-9][0-9]*", number):
        raise SystemExit("expected a virtual display")
    args = ["Xvfb", number, "-screen", "0", "1600x1000x24"]
    marker = f"OPENARC_TEST_XVFB={ROOT}"
    if create and not matching(f"Xvfb {number}"):
        subprocess.Popen(["env", marker, *args], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL, start_new_session=True)
        time.sleep(1)
    pids = matching(f"Xvfb {number}")
    if len(pids) == 1:
        process = PROC / str(pids[0])
        if ((process / "exe").readlink() == Path("/usr/bin/Xvfb")
                and (process / "cmdline").read_bytes().split(b"\0") == [*map(os.fsencode, args), b""]
                and marked(pids[0], marker)):
            if create:
                windows = subprocess.check_output(["xdotool", "search", "--onlyvisible", "--maxdepth", "1",
                                                   "--name", ""], env=dict(os.environ, DISPLAY=number), timeout=5)
                if len(windows.split()) != 1:
                    raise SystemExit(f"test Xvfb {number} is occupied")
            return
    raise SystemExit(f"no verified test Xvfb on {number}")


def begin(token, number, ports):
    if not hasattr(os, "pidfd_open") or not hasattr(signal, "pidfd_send_signal"):
        raise SystemExit("test cleanup requires pidfds")
    try:
        with LOCK.open("x") as lock:
            lock.write(token)
    except FileExistsError:
        raise SystemExit(f"Linux fixture already reserved by another run ({LOCK})")
    try:
        if ports and (matching(BROWSER + " .*--runtime-suffix=parity-check") or any(
                re.search(r" /tmp/openarc-parity-i?bus(-[0-9]+)?$", line)
                for line in (PROC / "net/unix").read_text().splitlines())):
            raise SystemExit("the Linux parity fixture is already in use")
        for port in ports:
            with socket.socket() as probe:
                probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                probe.bind(("127.0.0.1", int(port)))
        if number != ":0":
            display(number, True)
    except BaseException:
        LOCK.unlink()
        raise


def reserved(token):
    """Whether the run owns the fixture. A lane's token is its run's with the lane's number after it."""
    run = LOCK.read_text()
    return token == run or bool(re.fullmatch(re.escape(run) + "-[0-9]+", token))


def lane(token, number):
    """A lane's display. The run it belongs to has the reservation."""
    if not reserved(token):
        raise SystemExit("different Linux test owns the fixture")
    display(number, True)


def identity(stat):
    # Fields 1, 6 and 22. A Linux task name in parentheses may itself contain spaces or parentheses.
    prefix, _, fields = stat.rpartition(") ")
    values = fields.split()
    return int(prefix.split()[0]), int(values[3]), int(values[19])


def receipt(token):
    return LOCK.with_name(f".{token}.leader")


def launch(token):
    try:
        number, stat = receipt(token).read_text().splitlines()
        pid, sid, start = identity(stat)
        if pid == sid and pid > 1 and start > 0:
            return number, sid, start
    except (FileNotFoundError, ValueError, IndexError):
        pass
    return None


def belongs(pid, owner):
    if not owner:
        return False
    _, sid, start = owner
    try:
        child = identity((PROC / str(pid) / "stat").read_text())
        leader = identity((PROC / str(sid) / "stat").read_text())
        return child[0] == pid and child[1] == sid and child[2] >= start and leader == (sid, sid, start)
    except (FileNotFoundError, ProcessLookupError, PermissionError, ValueError, IndexError):
        return False


def leader_stopped(owner):
    """A pidfd is readable on exit. The parent may not yet have reaped its zombie."""
    _, pid, start = owner
    try:
        stat = (PROC / str(pid) / "stat").read_text()
        if identity(stat) != (pid, pid, start):
            return True  # The PID has been reused. Never signal its new owner.
        return stat.rpartition(") ")[2].split()[0] in ("Z", "X")
    except FileNotFoundError:
        return True
    except (ValueError, IndexError, PermissionError):
        return False


def arguments(pid):
    raw = (PROC / str(pid) / "cmdline").read_bytes().rstrip(b"\0")
    # Chromium rewrites its title into one flattened argv[0]. Preserve normal arguments containing spaces.
    return raw.split(b"\0") if b"\0" in raw else raw.split()


def chat_server(pid, owner):
    # The worker waits for its MCP child, which starts a session of its own. Verify the parent while it is alive.
    try:
        stat = (PROC / str(pid) / "stat").read_text()
        parent = int(stat.rpartition(") ")[2].split()[1])
        return belongs(parent, owner) and re.fullmatch(CHAT_WORKER, os.fsdecode(arguments(parent)[0]))
    except (FileNotFoundError, ProcessLookupError, PermissionError, ValueError, IndexError):
        return False


def control(token, action):
    if not reserved(token):
        raise SystemExit("different Linux test owns the fixture")
    owner = launch(token)
    if action == "renderers":
        for pid in matching(BROWSER + " .*--type=renderer"):
            try:
                flags = arguments(pid)
                if b"--type=renderer" in flags and belongs(pid, owner):
                    process = PROC / str(pid)
                    status = (process / "status").read_text()
                    mode = re.search(r"^Seccomp:\s+(\d+)", status, re.MULTILINE)
                    unsafe = any(a.split(b"=", 1)[0] == b"--no-sandbox" for a in flags)
                    print(pid, mode[1] if mode else "missing", int(unsafe))
            except (ProcessLookupError, FileNotFoundError):
                continue
        return
    pattern = {"cursor": CURSOR, "web": BROWSER, "restart": BROWSER, "stop": f"({BROWSER}|{CHAT_WORKER}|{SERVICES})"}[action]
    pending = select.poll()
    waiting = set()
    handles = set()
    try:
        # Keep the leader alive until its web apps have been identified.
        for pid in sorted(matching(pattern), key=lambda p: bool(owner and p == owner[1])):
            try:
                # Open first. Even if the PID is recycled after verification, the signal cannot reach its successor.
                fd = os.pidfd_open(pid)
                handles.add(fd)
                args = arguments(pid)
                if not args or any(a.startswith(b"--type=") for a in args):
                    continue  # Sandboxed Chrome children leave with the browser.
                if action == "web" and not any(a.startswith(b"--web-app-bundle=") for a in args):
                    continue
                try:
                    if action == "stop" and args == [os.fsencode(ROOT / "linux/openarc"), b"mcp"]:
                        if not chat_server(pid, owner):
                            continue
                    elif re.fullmatch(f"({BROWSER}|{CHAT_WORKER})", os.fsdecode(args[0])):
                        if not belongs(pid, owner):
                            continue
                    elif not marked(pid, f"OPENARC_TEST_RUN={token}"):
                        continue
                except PermissionError:
                    continue
                signal.pidfd_send_signal(fd, signal.SIGTERM)
                pending.register(fd, select.POLLIN)
                waiting.add(fd)
            except (ProcessLookupError, FileNotFoundError):
                continue
        deadline = time.monotonic() + 10
        while waiting:
            for fd, _ in pending.poll(100):
                waiting.remove(fd)
                pending.unregister(fd)
            if waiting and time.monotonic() >= deadline:
                raise SystemExit("Linux test process did not exit")
    finally:
        for fd in handles:
            os.close(fd)
    if action in ("restart", "stop"):
        if action == "restart" and (not owner or launch(token) != owner or not leader_stopped(owner)):
            raise SystemExit("could not confirm the test browser stopped")
        receipt(token).unlink(missing_ok=True)
    if action == "stop" and LOCK.read_text() == token:
        LOCK.unlink()


def idle():
    """The build replaces files in this layout. Check actual executables, not process names."""
    if LOCK.exists():
        raise SystemExit(f"Linux test still owns the layout ({LOCK}). Stop it before linux-build.")
    directory = ROOT / "linux"
    for process in PROC.glob("[0-9]*"):
        try:
            program = (process / "exe").readlink()
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
        if directory in program.parents:
            raise SystemExit(f"Linux layout in use by PID {process.name} ({program.name}). "
                             "Close it before linux-build. No files replaced.")


def smoke(action, number=None):
    """linux-run, linux-stop and linux-shot are separate invocations sharing one private reservation."""
    if action == "run":
        import secrets
        idle()
        token = "smoke-" + secrets.token_hex(16)
        begin(token, number, [])
        print(token)
        return
    if action == "stop" and not LOCK.exists():
        return
    token = LOCK.read_text()
    if not re.fullmatch("smoke-[0-9a-f]{32}", token):
        raise SystemExit("not a linux-run reservation")
    if action == "stop":
        control(token, "stop")
        for tail in ("", ".conf"):
            (ROOT / f".{token}{tail}").unlink(missing_ok=True)
        return
    if number != ":0":
        display(number, False)
    owner = launch(token)
    if not owner or owner[0] != number or owner[1] not in matching(BROWSER) or not belongs(owner[1], owner):
        raise SystemExit(f"no verified linux-run window on {number}")
    print(owner[1])


def main(action, *args):
    if action == "idle":
        idle()
    elif action == "smoke":
        smoke(*args)
    elif action == "begin":
        begin(args[0], args[1], args[2:])
    elif action == "lane":
        lane(*args)
    else:
        control(args[0], action)


if __name__ == "__main__":
    main(*sys.argv[1:])
