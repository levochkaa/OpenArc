#!/usr/bin/env python3
"""Prints a package's dependencies on the system's libraries, from what the app's ELF files load (`DT_NEEDED`) and
do not carry themselves. deb: the build host's packages that hold those libraries, comma-separated, with the glibc
the app needs at least. rpm: the libraries' sonames as rpm's automatic requirements name them, `libX.so.N()(64bit)`."""

import argparse
import os
import re
import subprocess
import sys

# Part of glibc itself: the libc6/glibc requirement covers them.
GLIBC = {"libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "librt.so.1", "ld-linux-x86-64.so.2",
         "libresolv.so.2", "libutil.so.1", "libanl.so.1"}
# Loaded with dlopen, so no DT_NEEDED names them: EGL, which GPUI's GL renderer opens (Vulkan's loader comes with
# the Chrome engine's files).
DLOPENED = {"libEGL.so.1"}
LIBRARY_DIRS = ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/lib64", "/usr/lib64", "/lib", "/usr/lib"]


def elf_files(root: str):
    for folder, _, names in os.walk(root):
        for name in names:
            path = os.path.join(folder, name)
            if os.path.islink(path) or not os.path.isfile(path):
                continue
            with open(path, "rb") as file:
                if file.read(4) == b"\x7fELF":
                    yield path


def missing_libraries(path: str, dynamic: str) -> set[str]:
    """The libraries `path` loads that its own search path does not hold, from `readelf -d`'s output. A library of the
    same name elsewhere in the app does not count: Ladybird does not see the Vulkan loader in Chromium's folder."""
    folders = []
    for run_path in re.findall(r"\((?:RUNPATH|RPATH)\)\s+Library r(?:un)?path: \[([^\]]+)\]", dynamic):
        folders += [re.sub(r"\$ORIGIN|\$\{ORIGIN\}", lambda _: os.path.dirname(path), folder)
                    for folder in run_path.split(":")]
    needed = re.findall(r"\(NEEDED\)\s+Shared library: \[([^\]]+)\]", dynamic)
    return {name for name in needed if not any(os.path.exists(os.path.join(folder, name)) for folder in folders)}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--format", choices=["deb", "rpm"], required=True)
    parser.add_argument("root")
    args = parser.parse_args()

    needed = set()
    glibc = (2, 17)
    for path in elf_files(args.root):
        dynamic = subprocess.run(["readelf", "-dW", path], capture_output=True, text=True).stdout
        needed |= missing_libraries(path, dynamic)
        versions = subprocess.run(["readelf", "-VW", path], capture_output=True, text=True).stdout
        for major, minor in re.findall(r"GLIBC_(\d+)\.(\d+)", versions):
            glibc = max(glibc, (int(major), int(minor)))
    system = sorted((needed | DLOPENED) - GLIBC)

    if args.format == "rpm":
        requirements = [f"{soname}()(64bit)" for soname in system]
        requirements.append(f"libc.so.6(GLIBC_{glibc[0]}.{glibc[1]})(64bit)")
        print(",".join(requirements))
        return 0

    packages = set()
    missing = []
    for soname in system:
        path = next((os.path.join(folder, soname) for folder in LIBRARY_DIRS
                     if os.path.exists(os.path.join(folder, soname))), None)
        if path is None:
            missing.append(soname)
            continue
        owner = subprocess.run(["dpkg", "-S", os.path.realpath(path)], capture_output=True, text=True)
        if owner.returncode != 0:
            owner = subprocess.run(["dpkg", "-S", path], capture_output=True, text=True)
        if owner.returncode != 0:
            missing.append(soname)
            continue
        packages.add(owner.stdout.split(":", 1)[0].strip())
    if missing:
        print(f"error: no package of this host holds {', '.join(missing)}", file=sys.stderr)
        return 1
    packages.discard("libc6")
    print(",".join([f"libc6 (>= {glibc[0]}.{glibc[1]})"] + sorted(packages)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
