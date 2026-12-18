#!/usr/bin/env python3
"""Collect WebKit stores left by isolated macOS test bundles, never by runtime suffix alone."""

import argparse
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import time

PREFIX = "com.levochkaa.OpenArc."
TEST = re.compile(re.escape(PREFIX) + (
    r"(?:smoketest(?:\.r[0-9]{8}[a-z0-9]{3}|\.eval[a-z0-9]{6})?"
    r"|parity-(?:(?:interface|relaunch)-(?:appkit|gpui)-[0-9a-f]{14}|appkit|gpui|peer)"
    r"|scout-(?:appkit|frame|openin|panels|perm|prefs|safe|safewarm|site|split|switch|ui|v6)-[0-9a-f]{10}"
    r"|notice[0-9a-f]{8}-appkit|filetest-[0-9a-f]{12}-appkit)"
))
RETENTION = 7 * 86400


def in_use(root):
    apps = subprocess.check_output(["/usr/bin/lsappinfo", "list"], timeout=15)
    ids = re.findall(rb'bundleID="([^"]+)"', apps)
    if not ids:
        raise OSError("cannot identify running applications")
    active = {os.fsdecode(value).casefold() for value in ids}
    files = subprocess.check_output(["/usr/sbin/lsof", "-nP", "-Fn", "-u", str(os.getuid())], timeout=30)
    if not any(line.startswith(b"n/") for line in files.splitlines()):
        raise OSError("cannot identify open files")
    prefix = os.fsencode(f"n{root}/")
    for line in files.splitlines():
        if line.startswith(b"n/System/Volumes/Data/"):
            line = b"n" + line[len(b"n/System/Volumes/Data"):]
        if line.startswith(prefix):
            active.add(os.fsdecode(line[len(prefix):].split(b"/", 1)[0]).casefold())
    return active


def eligible(path, cutoff, device):
    info = path.lstat()
    if (info.st_uid != os.getuid() or info.st_dev != device or info.st_mtime >= cutoff
            or stat.S_ISLNK(info.st_mode)):
        return False
    if stat.S_ISDIR(info.st_mode):
        return all(eligible(child, cutoff, device) for child in path.iterdir())
    return stat.S_ISREG(info.st_mode)


def collect(root, finished=(), apply=False):
    if root.resolve() != root or not root.is_dir() or root.stat().st_uid != os.getuid():
        return
    now = time.time()
    device = root.stat().st_dev
    candidates = []
    for path in root.iterdir():
        if TEST.fullmatch(path.name) and path.is_dir() and not path.is_symlink():
            limit = now if path.name in finished else now - RETENTION
            info = path.lstat()
            if eligible(path, limit, device):
                candidates.append((path, limit, info.st_ino))
    if not candidates:
        return
    active = in_use(root)
    for path, limit, inode in candidates:
        if path.name.casefold() in active or path.lstat().st_ino != inode or not eligible(path, limit, device):
            continue
        if apply:
            shutil.rmtree(path)
        print(f"{'Removed' if apply else 'Would remove'} {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true", help="delete inactive test stores older than seven days")
    parser.add_argument("--finished", action="append", default=[], help="also clean this just-stopped test bundle")
    args = parser.parse_args()
    try:
        collect(Path.home() / "Library/WebKit", args.finished, args.apply)
    except (OSError, subprocess.SubprocessError) as error:
        sys.exit(f"WebKit test cleanup stopped: {error}")
