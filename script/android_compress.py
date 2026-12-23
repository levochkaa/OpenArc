#!/usr/bin/env python3
"""Compresses the native libraries of an APK that people download as a file: android_compress.py IN.apk OUT.apk

Google Play compresses the download itself, so the build keeps the libraries as they are and Android loads them straight
from the APK. Compressed ones have to be unpacked when the app is installed, which the manifest must allow.
The result is neither aligned nor signed: script/android_sign.sh --compress does both.
"""

import struct
import sys
import zipfile

EXTRACT_NATIVE_LIBS = 0x010104EA
RESOURCE_MAP, START_ELEMENT = 0x0180, 0x0102
TYPE_BOOLEAN = 0x12


def allow_unpacking(manifest: bytes) -> bytes:
    """Sets android:extractNativeLibs to true in a binary manifest that has it as false."""
    data = bytearray(manifest)
    name = None
    offset = struct.unpack_from("<H", data, 2)[0]
    while offset < len(data):
        kind, header, size = struct.unpack_from("<HHI", data, offset)
        if kind == RESOURCE_MAP:
            ids = struct.unpack_from(f"<{(size - header) // 4}I", data, offset + header)
            name = ids.index(EXTRACT_NATIVE_LIBS)
        elif kind == START_ELEMENT:
            element = offset + header
            start, step, count = struct.unpack_from("<HHH", data, element + 8)
            for index in range(count):
                attribute = element + start + index * step
                if struct.unpack_from("<I", data, attribute + 4)[0] != name:
                    continue
                if data[attribute + 15] != TYPE_BOOLEAN:
                    sys.exit("error: extractNativeLibs is not a boolean")
                struct.pack_into("<I", data, attribute + 16, 0xFFFFFFFF)
                return bytes(data)
        offset += size
    sys.exit("error: the manifest has no extractNativeLibs")


def main() -> None:
    source, target = sys.argv[1:]
    with zipfile.ZipFile(source) as before, zipfile.ZipFile(target, "w") as after:
        for entry in before.infolist():
            data = before.read(entry)
            if entry.filename == "AndroidManifest.xml":
                data = allow_unpacking(data)
            library = entry.filename.startswith("lib/") and entry.filename.endswith(".so")
            entry.extra = b""
            after.writestr(entry, data, zipfile.ZIP_DEFLATED if library else entry.compress_type, 9)


if __name__ == "__main__":
    main()
