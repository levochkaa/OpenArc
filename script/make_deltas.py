#!/usr/bin/env python3
"""Makes the Sparkle deltas of a release's archives, several at a time (script/create_sparkle_release.sh).

  script/make_deltas.py --tool BinaryDelta --build N [--maximum 5] UPDATES_DIR...

In each Sparkle directory, the archive of build N gets a delta from each of the newest archives before it, named as
`generate_appcast` names them. That tool makes the deltas it does not find one after another, some four minutes each,
and only signs those it finds. A delta that does not turn the old app into the new one stops the release.
"""

from __future__ import annotations

import argparse
import filecmp
import os
import plistlib
import re
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable, NamedTuple

APP = "OpenArc.app"
# The oldest Sparkle whose apps read the delta format the tool writes (generate_appcast's own rule for version 4).
SPARKLE_BUILD = 2041
# Files smaller than this do not weigh in the memory a delta takes.
LARGE_FILE = 1 << 20
# How long a delta takes to fill the memory it needs, in seconds.
START_PAUSE = 20.0


class Delta(NamedTuple):
    folder: Path
    old: Path
    new: Path
    path: Path
    memory: int


def archive_build(archive: Path) -> int | None:
    """The build in an archive's name: OpenArc-<Title>-<version>-<build>[-<architecture>].zip."""
    found = re.fullmatch(r".*-([0-9]+)(?:-(?:arm64|x64))?\.zip", archive.name)
    return int(found[1]) if found else None


def archives(folder: Path, build: int, maximum: int) -> tuple[Path, list[Path]]:
    """The new build's archive, and those it gets deltas from, newest first."""
    builds = {number: path for path in sorted(folder.glob("*.zip")) if (number := archive_build(path)) is not None}
    if build not in builds:
        raise SystemExit(f"error: no archive of build {build} in {folder}")
    return builds[build], [builds[number] for number in sorted(builds, reverse=True) if number < build][:maximum]


def unpack(archive: Path, folder: Path) -> Path:
    folder.mkdir(parents=True)
    subprocess.run(["/usr/bin/ditto", "-x", "-k", str(archive), str(folder)], check=True)
    app = folder / APP
    if not app.is_dir():
        raise RuntimeError(f"no {APP} in {archive}")
    return app


def files(app: Path) -> dict[str, Path]:
    return {str(Path(folder, name).relative_to(app)): Path(folder, name)
            for folder, _, names in os.walk(app) for name in names if not Path(folder, name).is_symlink()}


def memory(old: Path, new: Path) -> int:
    """What the tool takes for a delta: it compares every changed file at once, each with an index of eight bytes for
    each of the old file's (Sparkle's bsdiff.c)."""
    before, total = files(old), 0
    for name, path in files(new).items():
        earlier = before.get(name)
        if earlier is None or max(path.stat().st_size, earlier.stat().st_size) < LARGE_FILE:
            continue
        if not filecmp.cmp(earlier, path, shallow=False):
            total += 9 * earlier.stat().st_size + 3 * path.stat().st_size
    return total


def check_sparkle(app: Path) -> None:
    info = app / "Contents/Frameworks/Sparkle.framework/Resources/Info.plist"
    build = plistlib.loads(info.read_bytes())["CFBundleVersion"]
    if int(build.split(".")[0]) < SPARKLE_BUILD:
        raise RuntimeError(f"{app}: its Sparkle {build} does not read the deltas this makes")


def unused_memory() -> int:
    """What the Mac can hand out without swapping: free pages and the files it only caches."""
    pages = subprocess.run(["/usr/sbin/sysctl", "-n", "vm.page_free_count", "vm.page_pageable_external_count"],
                           capture_output=True, text=True, check=True).stdout.split()
    return sum(map(int, pages)) * os.sysconf("SC_PAGE_SIZE")


class Budget:
    """Memory the deltas under way may take together. Beside another, one starts only while the Mac has the memory for
    it and `reserve` more for the apps in use; with none under way it starts at once."""

    def __init__(self, total: int, reserve: int, unused: Callable[[], int] = unused_memory, pause: float = START_PAUSE):
        self.total, self.reserve, self.unused, self.pause = total, reserve, unused, pause
        self.taken: list[int] = []
        self.started = 0.0
        self.changed = threading.Condition()

    def fits(self, amount: int) -> bool:
        if not self.taken:
            return True
        # The one before has taken its memory by now, so what is unused no longer counts it.
        return (sum(self.taken) + amount <= self.total and time.monotonic() - self.started >= self.pause
                and self.unused() >= amount + self.reserve)

    def take(self, amount: int) -> int:
        with self.changed:
            while not self.fits(amount):
                self.changed.wait(self.pause / 4)
            self.taken.append(amount)
            self.started = time.monotonic()
        return amount

    def give(self, amount: int) -> None:
        with self.changed:
            self.taken.remove(amount)
            self.changed.notify_all()


def make(tool: Path, delta: Delta, work: Path, budget: Budget) -> str:
    taken = budget.take(delta.memory)
    try:
        started = time.monotonic()
        name = f"{delta.folder.name}-{delta.path.stem}"
        made, applied = work / f"{name}.delta", work / f"{name}.app"
        for arguments in (["create", delta.old, delta.new, made], ["apply", delta.old, applied, made]):
            result = subprocess.run(["/usr/bin/nice", str(tool), *map(str, arguments)], capture_output=True, text=True)
            if result.returncode:
                raise RuntimeError(f"{name}: BinaryDelta {arguments[0]} failed: "
                                   f"{(result.stderr or result.stdout).strip()[-400:]}")
        subprocess.run(["/bin/rm", "-rf", str(applied)], check=True)
        size = made.stat().st_size
        made.replace(delta.path)
        return f"{name}: {size / 1e6:.0f} MB in {time.monotonic() - started:.0f} s"
    finally:
        budget.give(taken)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folders", nargs="+", type=Path)
    parser.add_argument("--tool", type=Path, required=True, help="Sparkle's BinaryDelta")
    parser.add_argument("--build", type=int, required=True)
    parser.add_argument("--maximum", type=int, default=5, help="deltas of each archive (5)")
    parser.add_argument("--jobs", type=int, default=max(1, min(6, (os.cpu_count() or 2) // 3)),
                        help="deltas at a time, where the memory allows (a third of the cores, at most 6)")
    parser.add_argument("--memory", type=float, default=os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") / 2e9,
                        help="gigabytes the deltas may take together (half of the Mac's)")
    parser.add_argument("--reserve", type=float, default=6,
                        help="gigabytes left unused for the other apps when one more delta starts (6)")
    options = parser.parse_args()
    began = time.monotonic()
    # Beside the Sparkle directories: the same volume, so a finished delta moves into place whole.
    with tempfile.TemporaryDirectory(prefix="deltas.", dir=options.folders[0].parent) as folder, \
            ThreadPoolExecutor(options.jobs) as pool:
        work = Path(folder)
        plan = [(updates, *archives(updates, options.build, options.maximum)) for updates in options.folders]
        apps = {archive: pool.submit(unpack, archive, work / f"{updates.name}-{archive.stem}")
                for updates, new, earlier in plan for archive in (new, *earlier)}

        def planned(updates: Path, new: Path, old: Path) -> Delta:
            check_sparkle(apps[old].result())
            path = updates / f"{Path(APP).stem}{options.build}-{archive_build(old)}.delta"
            return Delta(updates, apps[old].result(), apps[new].result(), path,
                         memory(apps[old].result(), apps[new].result()))

        for app in apps.values():
            app.result()
        deltas = list(pool.map(lambda pair: planned(*pair),
                               [(updates, new, old) for updates, new, earlier in plan for old in earlier]))
        # The largest first, so none of them is left to run alone at the end.
        deltas.sort(key=lambda delta: -delta.memory)
        budget = Budget(int(options.memory * 1e9), int(options.reserve * 1e9))
        making = [pool.submit(make, options.tool, delta, work, budget) for delta in deltas]
        try:
            for made in making:
                print(made.result(), flush=True)
        except RuntimeError as error:
            for made in making:
                made.cancel()
            sys.exit(f"error: {error}")
    print(f"{len(deltas)} deltas in {(time.monotonic() - began) / 60:.1f} min")


if __name__ == "__main__":
    main()
