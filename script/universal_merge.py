#!/usr/bin/env python3
"""Merges an arm64 and an x86_64 build of one bundle into a universal one.

Usage: universal_merge.py ARM64 X86_64 OUTPUT

ARM64 and X86_64 are parallel trees: a framework, an app or a single Mach-O
file. A Mach-O file present in both is merged with lipo; any other file must be
the same in both, except for Info.plist build keys and the architecture-specific
crate notices in Ladybird's license bundle. A file in only one tree is copied: a per-architecture
resource such as the Chrome engine's snapshot_blob.<arch>.bin. Symbolic links
must point to the same place. Code signatures are left out: the merged bundle
is signed again (script/stage_engines.sh, script/sign_release_app.sh).
"""

import filecmp
import os
import plistlib
import shutil
import stat
import subprocess
import sys

MACHO_MAGICS = {
    b"\xfe\xed\xfa\xce",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"\xbe\xba\xfe\xca",
}
# Keys a toolchain or SDK writes, which may differ between two builds.
BUILD_ENVIRONMENT_KEYS = {
    "BuildMachineOSBuild",
    "DTCompiler",
    "DTPlatformBuild",
    "DTPlatformName",
    "DTPlatformVersion",
    "DTSDKBuild",
    "DTSDKName",
    "DTXcode",
    "DTXcodeBuild",
}
SIGNATURES = {"_CodeSignature", "CodeResources"}


class MergeError(Exception):
    pass


def is_macho(path):
    with open(path, "rb") as file:
        return file.read(4) in MACHO_MAGICS


def lipo(arm64, x86_64, output):
    # 16 KB segment alignment for both slices, as Chrome's own universal build does.
    subprocess.check_call(
        ["lipo", "-create", "-segalign", "x86_64", "0x4000", "-segalign", "arm64", "0x4000",
         arm64, x86_64, "-output", output]
    )


def merge_plists(arm64, x86_64, output):
    with open(arm64, "rb") as file:
        first = plistlib.load(file)
    with open(x86_64, "rb") as file:
        second = plistlib.load(file)
    for key in set(first) | set(second):
        if first.get(key) == second.get(key):
            continue
        if key not in BUILD_ENVIRONMENT_KEYS:
            raise MergeError(f"{arm64}: {key} differs between the architectures")
        first.pop(key, None)
    with open(output, "wb") as file:
        plistlib.dump(first, file)


def merge_ladybird_licenses(arm64, x86_64, output):
    # The two Rust targets can pull in different crates. Keep the original compressed
    # bundle only if it covers every line of the other, in order and with repetitions.
    brotli = shutil.which("brotli")
    if not brotli:
        raise MergeError("install brotli to compare Ladybird license bundles")
    notices = [(subprocess.check_output([brotli, "-dc", path]).splitlines(keepends=True), path)
               for path in (arm64, x86_64)]
    (required, _), (candidate, source) = sorted(notices, key=lambda item: len(item[0]))
    remaining = iter(candidate)
    if not required or not all(line in remaining for line in required):
        raise MergeError("neither Ladybird license bundle covers both architectures")
    shutil.copy2(source, output)


def merge_file(arm64, x86_64, output):
    if filecmp.cmp(arm64, x86_64, shallow=False):
        shutil.copy2(arm64, output)
    elif is_macho(arm64) and is_macho(x86_64):
        lipo(arm64, x86_64, output)
    elif output.endswith("/Resources/ladybird/LICENSES.txt.br"):
        merge_ladybird_licenses(arm64, x86_64, output)
    elif os.path.basename(output) == "Info.plist" or output.endswith("-Info.plist"):
        merge_plists(arm64, x86_64, output)
    else:
        raise MergeError(f"{arm64} and {x86_64} differ and are not Mach-O files")
    os.chmod(output, stat.S_IMODE(os.stat(arm64).st_mode))


def copy_entry(source, output):
    if os.path.islink(source):
        os.symlink(os.readlink(source), output)
    elif os.path.isdir(source):
        shutil.copytree(source, output, symlinks=True,
                        ignore=lambda _, names: [n for n in names if n in SIGNATURES])
    else:
        shutil.copy2(source, output)


def merge(arm64, x86_64, output):
    if os.path.islink(arm64) or os.path.islink(x86_64):
        if not (os.path.islink(arm64) and os.path.islink(x86_64)) or os.readlink(arm64) != os.readlink(x86_64):
            raise MergeError(f"{arm64}: the link differs between the architectures")
        os.symlink(os.readlink(arm64), output)
    elif os.path.isdir(arm64) and os.path.isdir(x86_64):
        os.mkdir(output)
        for name in sorted(set(os.listdir(arm64)) | set(os.listdir(x86_64))):
            if name in SIGNATURES:
                continue
            first, second = os.path.join(arm64, name), os.path.join(x86_64, name)
            if not os.path.lexists(second):
                copy_entry(first, os.path.join(output, name))
            elif not os.path.lexists(first):
                copy_entry(second, os.path.join(output, name))
            else:
                merge(first, second, os.path.join(output, name))
        os.chmod(output, stat.S_IMODE(os.stat(arm64).st_mode))
    elif os.path.isfile(arm64) and os.path.isfile(x86_64):
        merge_file(arm64, x86_64, output)
    else:
        raise MergeError(f"{arm64}: a file in one tree, a folder in the other")


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    arm64, x86_64, output = sys.argv[1:]
    if os.path.lexists(output):
        sys.exit(f"error: {output} exists")
    try:
        merge(arm64, x86_64, output)
    except (MergeError, subprocess.CalledProcessError) as error:
        if os.path.isdir(output) and not os.path.islink(output):
            shutil.rmtree(output)
        elif os.path.lexists(output):
            os.remove(output)
        sys.exit(f"error: {error}")


if __name__ == "__main__":
    main()
