#!/usr/bin/env python3
"""Joins the appcasts of one edition's builds, one per architecture, into the one its apps read.

Usage: merge_appcasts.py APPCAST... > OUTPUT

Each appcast holds the one release `generate_appcast` was run for. Sparkle offers a Mac the first of several items
with the same version that the Mac can run, so the Apple silicon appcast comes first: its item carries
`sparkle:hardwareRequirements` arm64, which `generate_appcast` writes for a bundle without an Intel slice, and Intel
Macs pass over it to the next one. An Apple silicon item without it would reach Intel Macs, so that stops the merge.
"""

import re
import sys

ITEM = re.compile(r"[ \t]*<item>.*?</item>[ \t]*\r?\n?", re.DOTALL)
ARM64 = re.compile(r"<sparkle:hardwareRequirements>\s*arm64\s*</sparkle:hardwareRequirements>")


class AppcastError(Exception):
    pass


def merge(appcasts):
    items = []
    for number, appcast in enumerate(appcasts, start=1):
        found = ITEM.findall(appcast)
        if len(found) != 1:
            raise AppcastError(f"appcast {number} has {len(found)} items, not 1")
        items += found
    *earlier, _ = items
    if not all(ARM64.search(item) for item in earlier):
        raise AppcastError("an item before the last runs on every Mac, so no Mac would get the ones after it")
    return ITEM.sub(lambda _: "".join(items), appcasts[0], count=1)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    try:
        sys.stdout.write(merge([open(path, encoding="utf-8", newline="").read() for path in sys.argv[1:]]))
    except AppcastError as error:
        sys.exit(f"error: {error}")


if __name__ == "__main__":
    main()
