#!/usr/bin/env python3
"""Local edits so a mac/arm64 or win/x64 Chrome engine tree generates and builds
on a Linux x64 host.

Usage: crossfix.py CHROMIUM_SRC

Idempotent; engine_build.sh runs it before gn gen. These edits only make the
cross build possible; they are not OpenArc changes, so they stay out of
Chromium/chromium_src and Chromium/engine.
"""

import pathlib
import sys

src = pathlib.Path(sys.argv[1])


def edit(relative, old, new, marker, count=1, needed_while=None):
    path = src / relative
    if not path.exists():
        print(f"{relative}: not in this tree")
        return
    text = path.read_text()
    if marker in text:
        print(f"{relative}: already fixed")
        return
    if needed_while is not None and needed_while not in text:
        print(f"{relative}: fixed upstream")
        return
    found = text.count(old)
    if found < count:
        raise SystemExit(f"error: {relative}: expected text not found")
    path.write_text(text.replace(old, new))
    print(f"{relative}: fixed {found}")


# A cross build ships snapshot_blob.bin instead of the V8 context snapshot,
# which needs a target binary to run on the host. Bundle data listing it needs a
# public dep on the action that makes it.
snapshot = 'sources += [ "$root_out_dir/snapshot_blob.bin" ]'
for relative in ["chrome/BUILD.gn", "content/shell/BUILD.gn"]:
    edit(
        relative,
        snapshot,
        snapshot + '\n        public_deps += [ "//v8:run_mksnapshot_default" ]',
        "//v8:run_mksnapshot_default",
    )
