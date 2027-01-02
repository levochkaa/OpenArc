#!/usr/bin/env python3
"""Runs every quick test of OpenArc, on every system at once, and says in one table what failed.

    script/quick_tests.py                       # all of it
    script/quick_tests.py windows linux         # the desktop shell and the core there
    script/quick_tests.py --changed             # the lanes of what this branch and the working tree change
    script/quick_tests.py --only sidebar        # only tests and journeys with this in their name
    script/quick_tests.py windows:journeys      # one part of a lane
    script/quick_tests.py --list                # the lanes and what is in them

A lane is a system or a part of the repository, its parts run side by side:

    mac       the core's and the shell's Rust tests, and the regression journeys in memory (ui_journeys.py --windowless)
    linux     the same three on Linux, built and run on the build host
    walks     random walks through the shell's interface, in memory on the build host (ui_journeys.py --wander)
    windows   the same three on Windows, cross-built on the build host and run on the laptop, on no screen
    android   the Android app's unit tests on the JVM, on the build host (script/build_host.sh)
    server    the sync server's Rust tests
    website   the site's tests
    scripts   the tests of the scripts themselves, and the regression plan

None opens a window, starts a simulator or touches a running OpenArc. The Swift tests of the Mac and iOS apps need
Xcode, and gestures need a simulator: ./build.sh test, ./build.sh ios-test and script/mobile_journeys.py.

Linux and Windows build in one tree on the build host, /Users/lev/OpenArcTests/tree, which every checkout shares, so a
new one starts warm; one run at a time has it, the next waits. The laptop has what its tests read at the same path of
its C: drive, so the paths compiled into the tests hold there too. What compiles on this Mac waits for a slot
(docs/build-slots.md), one for all of it. OPENARC_DESKTOP_HOST and OPENARC_WINDOWS_HOST name
the machines (wsl, win). A machine that does not answer fails its lane.

Exit status: 0 when everything passed, 1 when something failed, 2 for a wrong command. Standard library only.
"""

from __future__ import annotations

import argparse
import contextlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from concurrent import futures
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD_HOST = os.environ.get("OPENARC_DESKTOP_HOST", "wsl")
WINDOWS_HOST = os.environ.get("OPENARC_WINDOWS_HOST", "win")
# The same path on the build host and, after its drive's letter, on Windows.
TREE = "/Users/lev/OpenArcTests/tree"
WINDOWS_DRIVE = "/mnt/c"
WINDOWS_TARGET = "x86_64-pc-windows-msvc"
# How large each target folder of the tree may grow, in KB.
TARGET_LIMIT = 40 * 1024 * 1024
# What the desktop's tests are built from and read.
SOURCES = ("project.yml", "Core", "Desktop", "ThirdParty/gpui", "Packaging", "Support/ChatAgent", "Sources/Shared",
           "Sources/Browser", "Sources/BrowseriOS/Resources", "script")
# What they read while they run, for the laptop.
READ_ON_WINDOWS = ("project.yml", "script", "Core", "Desktop", "Sources/Browser", "Sources/BrowseriOS/Resources")
CORE_CRATES = ("openarc-core", "openarc-sync-protocol", "openarc-userscripts", "openarc-foundation-json")
# How many random walks a run takes, and how many of them are the same each time: those tell what an edit broke, the
# rest look for what nobody has met yet.
WALKS = 48
KEPT_WALKS = 24
# What this run was asked for: how many, and the first one's number.
WALKS_ASKED: list[int | None] = [WALKS, None]
# One test program or script past this hangs.
LIMIT = 600
# The same for the Android tests, which may wait for other checkouts' builds first.
ANDROID_LIMIT = 3600
PATH_ON_HOST = ("export PATH=$HOME/.cargo/bin:$HOME/chrome-engine-linux/chromium/src/third_party/llvm-build/"
                "Release+Asserts/bin:$PATH; ")

# The lanes a changed file belongs to, the first that fits.
CHANGED = (
    (r"Website/", ("website",)),
    (r"Backend/", ("server",)),
    (r"Core/openarc-sync-protocol/", ("mac", "linux", "windows", "android", "server")),
    (r"Core/", ("mac", "linux", "windows", "android")),
    (r"Desktop/|ThirdParty/gpui/|Packaging/nix/", ("mac", "linux", "walks", "windows")),
    (r"script/regression/|script/ui_journeys\.py|script/gpui_shell/parity/pages/",
     ("mac", "linux", "walks", "windows", "scripts")),
    (r"Android/", ("android",)),
    (r"Sources/Browser/|Sources/Shared/", ("mac", "scripts")),
    (r"script/|Packaging/|docs/regression-journeys\.md", ("scripts",)),
)


class Failed(RuntimeError):
    """A part that could not run at all; the message says why."""


class Part:
    """One thing a lane runs, and what came of it."""

    def __init__(self, lane: str, name: str, out: Path):
        self.lane, self.name = lane, name
        self.log = out / f"{lane}-{name}.log"
        self.passed = 0
        self.failures: list[str] = []
        self.seconds = 0.0

    def run(self, work) -> None:
        began = time.monotonic()
        try:
            work(self)
        except Failed as error:
            self.failures.append(str(error))
        except subprocess.TimeoutExpired as error:
            self.failures.append(f"no end in {error.timeout:.0f} s")
        self.seconds = time.monotonic() - began
        say(f"{'FAIL' if self.failures else 'ok  '} {self.lane:8} {self.name:9} "
            f"{self.passed:5} passed  {self.seconds:5.1f} s")
        for failure in self.failures[:20]:
            say(f"       {failure}")
        if self.failures:
            say(f"       {self.log}")


print_lock = threading.Lock()


def say(line: str) -> None:
    with print_lock:
        print(line, flush=True)


def run(part: Part, command: list[str], limit: int = LIMIT, **more) -> subprocess.CompletedProcess:
    """Runs a command to its end; everything it writes goes to the part's log too."""
    done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                          errors="replace", timeout=limit, **more)
    with part.log.open("a", encoding="utf-8") as log:
        log.write(f"$ {shlex.join(command)[:500]}\n{done.stdout}\n")
    return done


RUST_RESULT = re.compile(r"^test result: \w+\. (\d+) passed; (\d+) failed", re.MULTILINE)
RUST_FAILURE = re.compile(r"^test (\S+) (?:- should panic )?\.\.\. FAILED|^(\S+) --- FAILED", re.MULTILINE)
JOURNEY = re.compile(r"^(ok  |FAIL) (\S+)  [\d.]+ s.*$(?:\n +(.+))?", re.MULTILINE)


def rust_results(part: Part, done: subprocess.CompletedProcess) -> None:
    """Counts what Rust's test programs printed."""
    results = RUST_RESULT.findall(done.stdout)
    part.passed += sum(int(passed) for passed, _ in results)
    named = [first or second for first, second in RUST_FAILURE.findall(done.stdout)]
    part.failures += named
    if done.returncode and not named:
        part.failures.append(first_error(done.stdout) or f"exit status {done.returncode}")


def journey_results(part: Part, done: subprocess.CompletedProcess) -> None:
    played = JOURNEY.findall(done.stdout)
    part.passed += sum(1 for state, *_ in played if state.strip() == "ok")
    failed = [f"{name}: {why.strip()}" for state, name, why in played if state == "FAIL"]
    part.failures += failed
    if done.returncode and not failed:
        part.failures.append(first_error(done.stdout) or f"exit status {done.returncode}")


def first_error(text: str) -> str:
    """The line of a build's output that says what is wrong."""
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    named = [line for line in lines if re.match(r"(error|fatal|e: |FAILURE)", line)]
    return (named or lines[-1:] or [""])[0][:300]


# The Mac, and what runs there.


def mac_rust(command: str, words: str):
    def work(part: Part) -> None:
        environment = dict(os.environ, CARGO_BUILD_JOBS=os.environ.get("CARGO_BUILD_JOBS", "6"))
        if words and command == "gpui_shell.sh":
            environment["OPENARC_GPUI_TEST_ARGS"] = words
        rust_results(part, run(part, ["nice", str(ROOT / "script" / command), "test"], env=environment))
    return work


def mac_journeys(words: str):
    def work(part: Part) -> None:
        command = [sys.executable, str(ROOT / "script/ui_journeys.py"), "--windowless",
                   "--out", str(part.log.with_suffix(""))]
        journey_results(part, run(part, ["nice", *command, *journeys_named(words)]))
    return work


def journeys_named(words: str) -> list[str]:
    """`--only` for each journey with `words` in its name."""
    if not words:
        return []
    named = [path.stem for path in sorted((ROOT / "script/regression/journeys").glob("*.ui")) if words in path.stem]
    return [argument for name in named for argument in ("--only", name)] or ["--only", words]


def android(words: str):
    def work(part: Part) -> None:
        reports = ROOT / "Android"
        # Gradle keeps a module's results from its last run when nothing in it changed, and those count.
        arguments = ["--tests", f"*{words}*"] if words else ["--continue"]
        # It builds the core first when that changed.
        done = run(part, [str(ROOT / "script/android.sh"), "test", "testDebugUnitTest", *arguments], ANDROID_LIMIT)
        from xml.etree import ElementTree

        for report in sorted(reports.glob("*/build/test-results/testDebugUnitTest/*.xml")):
            suite = ElementTree.parse(report).getroot()
            for case in suite.iter("testcase"):
                if case.find("failure") is not None or case.find("error") is not None:
                    part.failures.append(f"{case.get('classname', '').rpartition('.')[2]}.{case.get('name')}")
                elif case.find("skipped") is None:
                    part.passed += 1
        if done.returncode and not part.failures:
            part.failures.append(first_error(done.stdout))
    return work


def server(words: str):
    def work(part: Part) -> None:
        rust_results(part, run(part, ["nice", "cargo", "test", "--quiet", *([words] if words else [])],
                               cwd=ROOT / "Backend"))
    return work


def website(_: str):
    def work(part: Part) -> None:
        folder = ROOT / "Website"
        if not (folder / "node_modules").exists():
            done = run(part, ["npm", "ci", "--prefer-offline", "--no-audit", "--no-fund"], cwd=folder)
            if done.returncode:
                raise Failed(first_error(done.stdout))
        done = run(part, ["npm", "test"], cwd=folder)
        counted = re.findall(r"(?:Tests\s+|^. pass )(\d+)", re.sub(r"\x1b\[[\d;]*m", "", done.stdout), re.MULTILINE)
        part.passed += sum(int(count) for count in counted)
        if done.returncode:
            part.failures += re.findall(r"^\s*(?:FAIL|not ok|✖|×)\s+(.+)$", done.stdout, re.MULTILINE)[:20] or [
                first_error(done.stdout)]
    return work


def scripts(words: str):
    def one(path: Path) -> tuple[Path, subprocess.CompletedProcess]:
        command = [sys.executable, str(path)]
        try:
            return path, subprocess.run(command, capture_output=True, text=True, timeout=LIMIT, cwd=ROOT)
        except subprocess.TimeoutExpired:
            return path, subprocess.CompletedProcess(command, 1, "", f"no end in {LIMIT} s")

    def work(part: Part) -> None:
        files = [*sorted((ROOT / "script").glob("test_*.py")), *sorted((ROOT / "script/gpui_shell").glob("test_*.py")),
                 ROOT / "script/regression/validate.py"]
        files = [path for path in files if words in path.name]
        with ThreadPoolExecutor(6) as pool, part.log.open("a", encoding="utf-8") as log:
            for path, done in pool.map(one, files):
                log.write(f"$ {path.name}\n{done.stdout}{done.stderr}\n")
                if done.returncode:
                    part.failures.append(f"{path.relative_to(ROOT)}: {(done.stderr or done.stdout).strip()[-200:]}")
                else:
                    counted = re.search(r"^Ran (\d+) test", done.stderr, re.MULTILINE)
                    part.passed += int(counted[1]) if counted else 1
    return work


# Linux and Windows.


def host(part: Part, command: str, limit: int = LIMIT) -> subprocess.CompletedProcess:
    return run(part, ["ssh", "-o", "ConnectTimeout=10", "-o", "BatchMode=yes", BUILD_HOST, command], limit)


class Tree:
    """The build host's tree with this checkout's sources in it, kept while this run has parts that build there."""

    def __init__(self, out: Path):
        self.part = Part("host", "sources", out)
        self.holder: subprocess.Popen | None = None
        self.ready = threading.Event()
        self.problem = ""

    def open(self) -> None:
        try:
            self._open()
        except (Failed, OSError, subprocess.SubprocessError) as error:
            self.problem = str(error)
        self.ready.set()

    def _open(self) -> None:
        folder = str(Path(TREE).parent)
        # The lock is this connection's: it ends with the run at the latest, however that ends.
        self.holder = subprocess.Popen(
            ["ssh", "-o", "ConnectTimeout=10", "-o", "BatchMode=yes", BUILD_HOST,
             f"mkdir -p {TREE} && exec 9>{folder}/.lock && {{ flock -n 9 || {{ echo waiting; flock 9; }}; }} && "
             "echo ready && cat"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        line = self.holder.stdout.readline().strip()
        if line == "waiting":
            say("     another run has the build host's tree; waiting for it")
            line = self.holder.stdout.readline().strip()
        if line != "ready":
            raise Failed(f"{BUILD_HOST} does not answer: {self.holder.stderr.read().strip()[-300:]}")
        # Every rebuild leaves its old crates behind, and the build host's disk image only grows: past the limit the
        # builds start over.
        host(self.part, f"cd {TREE} && for built in Core/target Desktop/target; do "
                        f"[ $(du -sk $built 2>/dev/null | cut -f1 || echo 0) -lt {TARGET_LIMIT} ] || rm -rf $built; done")
        # By content: a file that changes gets the host's time, so Cargo rebuilds it whatever the checkout's says.
        done = run(self.part, ["rsync", "-rlpz", "--checksum", "--delete", "--delete-excluded", "--exclude", "target",
                               "--exclude", "__pycache__", "--exclude", ".git", "--filter", "P target", "-R",
                               *SOURCES, f"{BUILD_HOST}:{TREE}/"], cwd=ROOT)
        if done.returncode:
            raise Failed(f"the sources did not reach {BUILD_HOST}: {first_error(done.stdout)}")

    def wait(self) -> None:
        self.ready.wait()
        if self.problem:
            raise Failed(self.problem)

    def close(self) -> None:
        if self.holder and self.holder.poll() is None:
            self.holder.stdin.close()
            try:
                self.holder.wait(10)
            except subprocess.TimeoutExpired:
                self.holder.kill()


# Which programs a build made: Cargo's JSON lines on standard input, a program and its package's folder a line on
# standard output, and what the compiler said on standard error.
PROGRAMS = r"""
import json, os, sys
for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if message.get("reason") == "compiler-message":
        sys.stderr.write(message["message"].get("rendered") or "")
    elif message.get("reason") == "compiler-artifact" and message.get("executable"):
        if message["profile"]["test"] or "example" in message["target"]["kind"]:
            print(message["executable"], os.path.dirname(message["manifest_path"]), sep="\t")
"""


def built(part: Part, folder: str, command: str, windows: bool) -> list[tuple[str, str]]:
    """Builds in the host's tree: the programs, each with its package's folder."""
    # Windows has a target folder of its own, so both systems' builds run side by side.
    environment = f"{PATH_ON_HOST}export CARGO_BUILD_JOBS=12 CARGO_TERM_COLOR=never"
    if windows:
        environment += " CARGO_TARGET_DIR=target/windows"
        # Each cargo-xwin writes its links to clang anew, and two at once trip over each other: a folder of its own for
        # each part, with the one copy of Windows' SDK in it.
        cache = f"$HOME/.cache/openarc-tests/{part.name}"
        environment += (f" XWIN_CACHE_DIR={cache}; mkdir -p {cache} ~/.cache/cargo-xwin/xwin; "
                        f"ln -sfn ~/.cache/cargo-xwin/xwin {cache}/xwin")
    done = host(part, f"set -o pipefail; {environment}; cd {TREE}/{folder} && nice {command} --message-format=json | "
                      f"python3 -c {shlex.quote(PROGRAMS)}", 900)
    programs = [tuple(line.split("\t")) for line in done.stdout.splitlines() if re.match(r"/\S+\t/", line)]
    if done.returncode or not programs:
        raise Failed(f"the build failed: {first_error(done.stdout)}")
    return programs


def remote_parts(tree: Tree, windows: bool, words: str) -> dict[str, object]:
    """The core, the shell and the journeys on the build host, or on the laptop."""
    cargo = "cargo xwin" if windows else "cargo"
    target = f" --target {WINDOWS_TARGET}" if windows else ""
    shell_cargo = f"python3 linux_cargo.py" if not windows else cargo

    def tests(folder: str, commands: list[str]):
        def work(part: Part) -> None:
            tree.wait()
            programs = [program for command in commands for program in built(part, folder, command, windows)]
            rust_results(part, play(part, sorted(set(programs)), ["--programs"], words))
        return work

    def journeys(part: Part) -> None:
        tree.wait()
        command = f"{shell_cargo} build -p openarc-shell --example ui_check --features ui-check{target}"
        (program, _), = built(part, "Desktop", command, windows)
        journey_results(part, play(part, [(program, f"{TREE}/Desktop")], ["--journeys"], words))

    def play(part: Part, programs: list[tuple[str, str]], how: list[str], words: str):
        if not windows:
            listed = shlex.quote(json.dumps(programs))
            return host(part, f"cd {TREE} && nice python3 script/quick_tests.py {how[0]} {listed} "
                              f"{f'--only {shlex.quote(words)}' if words else ''}")
        return on_windows(part, programs, how[0], words)

    def walks(part: Part) -> None:
        tree.wait()
        command = f"{shell_cargo} build -p openarc-shell --example ui_check --features ui-check"
        (program, _), = built(part, "Desktop", command, False)
        out = "/tmp/openarc-walks"
        walk_results(part, host(
            part, f"cd {TREE} && mkdir -p {out} && nice python3 script/ui_journeys.py --windowless "
                  f"{' '.join(walk_options(*WALKS_ASKED))} --program {shlex.quote(program)} --out {out}"))

    crates = " ".join(f"-p {crate}" for crate in CORE_CRATES)
    features = "--features openarc-core/bundled-sqlite"
    core = [f"{cargo} test --locked --no-run {crates} {features}{target}",
            # Its program is the Mac's and Linux's alone; Windows has the library.
            f"{cargo} test --locked --no-run --lib -p openarc-agent-cli{target}"]
    return {"walks": walks,
            "core": tests("Core", core),
            "shell": tests("Desktop", [f"{shell_cargo} test --workspace --no-run{target}"]),
            "journeys": journeys}


staging = threading.Lock()


def on_windows(part: Part, programs: list[tuple[str, str]], how: str, words: str) -> subprocess.CompletedProcess:
    """Copies the programs and what they read to the laptop's drive and runs them there, on no screen."""
    drive = f"{WINDOWS_DRIVE}{TREE}"
    # A folder for this part's programs alone, so one part never replaces what another runs.
    folder = f"bin/{part.name}"
    with staging:
        copied = host(part, f"set -e; mkdir -p {drive}/{folder}; cd {TREE}; "
                            f"rsync -rt --delete --exclude target -R {' '.join(READ_ON_WINDOWS)} {drive}/; "
                            f"rm -f {drive}/{folder}/*.exe; cp {' '.join(program for program, _ in programs)} "
                            f"{drive}/{folder}/")
    if copied.returncode:
        raise Failed(f"the programs did not reach the laptop: {first_error(copied.stdout)}")
    listed = [(f"{TREE}/{folder}/{program.rpartition('/')[2]}", package) for program, package in programs]
    # Quotes do not survive PowerShell's way to a program: the list goes through standard input.
    more = f" --only '{words}'" if words else ""
    return run(part, ["ssh", "-o", "ConnectTimeout=10", "-o", "BatchMode=yes", WINDOWS_HOST,
                      f"$env:PYTHONUTF8=1; cd C:{TREE}; python script/quick_tests.py {how} -{more}; "
                      "exit $LASTEXITCODE"], input=json.dumps(listed))


def clean_environment(home: str) -> dict[str, str]:
    """What a test program gets: nothing of the person's, no key, and a home of its own."""
    kept = ("PATH", "SYSTEMROOT", "SystemRoot", "LANG", "RUST_BACKTRACE", "COMSPEC", "PATHEXT", "NUMBER_OF_PROCESSORS")
    environment = {name: os.environ[name] for name in kept if name in os.environ}
    environment |= {name: home for name in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR")}
    return environment


def play_programs(programs: list[list[str]], words: str) -> int:
    """Runs Rust test programs here, each in its package's folder, and prints what they print."""
    def one(program: list[str]) -> subprocess.CompletedProcess:
        path, folder = program
        with tempfile.TemporaryDirectory(prefix="oa-tests-", ignore_cleanup_errors=True) as home:
            environment = clean_environment(home)
            if sys.platform == "linux" and os.access("/dev/shm", os.W_OK):
                # The tests' databases ask the disk to keep every change, which takes the build host a minute in all.
                environment["TMPDIR"] = memory.name
            try:
                return subprocess.run([os.path.abspath(path), *([words] if words else [])], cwd=folder,
                                      stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                      text=True, encoding="utf-8", errors="replace", timeout=LIMIT - 60,
                                      env=environment)
            except (subprocess.TimeoutExpired, OSError) as error:
                return subprocess.CompletedProcess(path, 1, f"error: {Path(path).name}: {error}\n")

    status = 0
    memory = tempfile.TemporaryDirectory(prefix="oa-tests-", dir="/dev/shm" if sys.platform == "linux" else None,
                                         ignore_cleanup_errors=True)
    with memory, ThreadPoolExecutor(4) as pool:
        for (path, _), done in zip(programs, pool.map(one, programs)):
            print(f"== {Path(path).name}\n{done.stdout}")
            if done.returncode:
                status = 1
                if "test result: FAILED" not in done.stdout:
                    print(f"error: {Path(path).name} ended with {done.returncode}")
    return status


def play_journeys(programs: list[list[str]], words: str) -> int:
    (program, _), = programs
    folder = Path(tempfile.gettempdir()) / "openarc-quick-journeys"
    shutil.rmtree(folder, ignore_errors=True)
    return subprocess.run([sys.executable, str(ROOT / "script/ui_journeys.py"), "--windowless", "--program", program,
                           "--out", str(folder), *journeys_named(words)]).returncode


LANES = ("mac", "linux", "walks", "windows", "android", "server", "website", "scripts")


def parts_of(lane: str, tree: Tree, words: str) -> dict[str, object]:
    if lane == "mac":
        return {"core": mac_rust("rust_core.sh", words), "shell": mac_rust("gpui_shell.sh", words),
                "journeys": mac_journeys(words)}
    if lane in ("linux", "windows", "walks"):
        parts = remote_parts(tree, lane == "windows", words)
        return {name: work for name, work in parts.items() if (name == "walks") == (lane == "walks")}
    return {"tests": {"android": android, "server": server, "website": website, "scripts": scripts}[lane](words)}


class Turn:
    """This Mac's build slot, one for everything a run compiles here, taken when the first part asks for it."""

    def __init__(self):
        self.lock = threading.Lock()
        self.held = contextlib.ExitStack()
        self.taken = False

    def wait(self) -> None:
        with self.lock:
            if not self.taken and sys.platform == "darwin":
                # Here, as Windows, which runs this script too, has no such locks.
                sys.path.insert(0, str(ROOT / "script"))
                import build_slot

                self.held.enter_context(build_slot.slot("build", "quick_tests.py"))
            self.taken = True

    def before(self, work):
        def after(part: Part) -> None:
            self.wait()
            work(part)
        return after


def walk_options(count: int, seed: int | None) -> list[str]:
    """What `ui_journeys.py` takes for `count` walks: from `seed` on, or the kept ones and new ones."""
    if seed is not None:
        return ["--wander", str(count), "--seed", str(seed)]
    kept = min(count, KEPT_WALKS)
    return ["--wander", str(kept), "--fresh", str(count - kept)]


def walk_results(part: Part, done: subprocess.CompletedProcess) -> None:
    """The walks that passed and failed. The next run takes other new ones, so a new one says how to play it again."""
    part.passed += sum(int(count) for count in re.findall(r"^(\d+) of \d+ walks passed", done.stdout, re.MULTILINE))
    new = re.search(r"^new walks: (\d+) to (\d+)$", done.stdout, re.MULTILINE)
    failed = re.findall(r"^FAIL walk-(\d+) .*\n +(.+)", done.stdout, re.MULTILINE)
    for number, why in failed:
        fresh = new and int(new[1]) <= int(number) <= int(new[2])
        part.failures.append(f"walk-{number}: {why}" + (
            f" (a new walk, the fault may be older than your edit; again: script/quick_tests.py walks --walks 1 "
            f"--seed {number})" if fresh else ""))
    if done.returncode and not failed:
        part.failures.append(first_error(done.stdout))


def changed_lanes() -> list[str]:
    """The lanes of the files that differ from `main`, committed or not."""
    git = lambda *words: subprocess.run(["git", *words], cwd=ROOT, capture_output=True, text=True).stdout  # noqa: E731
    base = git("merge-base", "HEAD", "main").strip() or "HEAD"
    files = {*git("diff", "--name-only", base).splitlines(),
             *git("ls-files", "--others", "--exclude-standard").splitlines()}
    lanes = set()
    for name in files:
        lanes.update(next((lanes for pattern, lanes in CHANGED if re.match(pattern, name)), ()))
    return [lane for lane in LANES if lane in lanes]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("lanes", nargs="*", metavar="LANE", help=", ".join(LANES))
    parser.add_argument("--changed", action="store_true", help="the lanes of what differs from main")
    parser.add_argument("--only", default="", metavar="TEXT", help="only tests with this in their name")
    parser.add_argument("--walks", type=int, default=WALKS, metavar="COUNT",
                        help=f"how many random walks: the first {KEPT_WALKS} are the same each time, the rest new")
    parser.add_argument("--seed", type=int, help="the walks from this number on instead, none of them new")
    parser.add_argument("--list", action="store_true", help="name the lanes and stop")
    parser.add_argument("--out", type=Path, help="where the logs go")
    # How the other machines run what was built for them.
    parser.add_argument("--programs", help=argparse.SUPPRESS)
    parser.add_argument("--journeys", help=argparse.SUPPRESS)
    options = parser.parse_args()
    for given, play in ((options.programs, play_programs), (options.journeys, play_journeys)):
        if given:
            return play(json.loads(sys.stdin.read() if given == "-" else given), options.only)
    wanted: dict[str, set[str]] = {}
    for given in options.lanes:
        lane, _, part = given.partition(":")
        wanted.setdefault(lane, set()).update([part] if part else [])
    options.lanes = [lane for lane in LANES if lane in wanted] + sorted(set(wanted) - set(LANES))
    if unknown := set(options.lanes) - set(LANES):
        parser.error(f"no such lane: {', '.join(sorted(unknown))}; there are {', '.join(LANES)}")
    WALKS_ASKED[:] = options.walks, options.seed
    lanes = options.lanes or (changed_lanes() if options.changed else list(LANES))
    if options.list:
        print("\n".join(lanes))
        return 0
    if not lanes:
        print("Nothing here changes what a quick test covers.")
        return 0

    out = (options.out or Path(tempfile.mkdtemp(prefix="openarc-quick-"))).resolve()
    out.mkdir(parents=True, exist_ok=True)
    began = time.monotonic()
    tree = Tree(out)
    turn = Turn()
    parts: list[Part] = []
    try:
        with ThreadPoolExecutor(32) as pool:
            if {"linux", "windows", "walks"} & set(lanes):
                pool.submit(tree.open)
            there = []
            for lane in lanes:
                for name, work in parts_of(lane, tree, options.only).items():
                    if wanted.get(lane) and name not in wanted[lane]:
                        continue
                    part = Part(lane, name, out)
                    part.log.unlink(missing_ok=True)
                    parts.append(part)
                    done = pool.submit(part.run, turn.before(work) if lane in ("mac", "server") else work)
                    if lane in ("linux", "windows", "walks"):
                        there.append(done)
            # Other runs wait for the tree, and the parts left here may wait long for this Mac's slot.
            futures.wait(there)
            tree.close()
    finally:
        turn.held.close()
        tree.close()
    failed = [part for part in parts if part.failures]
    print(f"{sum(part.passed for part in parts)} passed, {sum(len(part.failures) for part in failed)} failed in "
          f"{time.monotonic() - began:.0f} s; logs in {out}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
