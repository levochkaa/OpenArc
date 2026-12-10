#!/usr/bin/env python3
"""Packs an AppDir as a type 2 AppImage: AppImage's runtime, then the AppDir as a SquashFS image (zstd), with the
update information written into the runtime's `.upd_info` section, which AppImageUpdate and other tools read."""

import argparse
import os
import shutil
import struct
import subprocess
import sys
import tempfile


def section(runtime: bytes, name: str) -> tuple[int, int]:
    """The file offset and size of an ELF64 section."""
    (shoff,) = struct.unpack_from("<Q", runtime, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", runtime, 0x3A)
    def header(index: int) -> tuple[int, int, int]:
        base = shoff + index * shentsize
        (name_offset,) = struct.unpack_from("<I", runtime, base)
        offset, size = struct.unpack_from("<QQ", runtime, base + 0x18)
        return name_offset, offset, size
    _, names, _ = header(shstrndx)
    for index in range(shnum):
        name_offset, offset, size = header(index)
        end = runtime.index(b"\0", names + name_offset)
        if runtime[names + name_offset:end].decode() == name:
            return offset, size
    raise SystemExit(f"error: the runtime has no {name} section")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", required=True)
    parser.add_argument("--appdir", required=True)
    parser.add_argument("--update-information", default="")
    parser.add_argument("--output", required=True)
    args = parser.parse_args()

    for required in ("AppRun", ".DirIcon"):
        if not os.path.lexists(os.path.join(args.appdir, required)):
            raise SystemExit(f"error: the AppDir has no {required}")
    if not any(name.endswith(".desktop") for name in os.listdir(args.appdir)):
        raise SystemExit("error: the AppDir has no desktop file at its top")

    runtime = bytearray(open(args.runtime, "rb").read())
    if runtime[8:11] != b"AI\x02":
        raise SystemExit("error: not a type 2 AppImage runtime")
    information = args.update_information.encode()
    offset, size = section(bytes(runtime), ".upd_info")
    if len(information) >= size:
        raise SystemExit(f"error: the update information is longer than {size - 1} bytes")
    runtime[offset:offset + size] = information + b"\0" * (size - len(information))

    with tempfile.TemporaryDirectory(dir=os.path.dirname(os.path.abspath(args.output))) as work:
        image = os.path.join(work, "image.squashfs")
        # Owned by root in the image and dated 1970, so the same AppDir packs the same bytes, which zsync's deltas
        # between releases build on.
        subprocess.run(
            ["mksquashfs", args.appdir, image, "-root-owned", "-noappend", "-comp", "zstd", "-Xcompression-level", "19",
             "-b", "1M", "-mkfs-time", "0", "-all-time", "0", "-quiet"],
            check=True,
        )
        partial = args.output + ".partial"
        with open(partial, "wb") as output:
            output.write(runtime)
            with open(image, "rb") as squashfs:
                shutil.copyfileobj(squashfs, output, 16 << 20)
        os.chmod(partial, 0o755)
        os.replace(partial, args.output)
    print(f"{args.output}: {os.path.getsize(args.output) / (1 << 20):.0f} MB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
