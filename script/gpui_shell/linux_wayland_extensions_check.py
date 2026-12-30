#!/usr/bin/env python3
"""Chrome's own dialogs about extensions on native Wayland, on the Linux build host: the store's install prompt, a
permission an extension asks for and an extension's removal. `linux_check.py` plays the same dialogs on X11.

  script/gpui_shell/linux_wayland_extensions_check.py                 at 100 % and 200 %, side by side
  script/gpui_shell/linux_wayland_extensions_check.py --scale=1.5     at one scale
  script/gpui_shell/linux_wayland_extensions_check.py --layout=PATH   a layout on the host other than the build's

Each scale has a compositor (Sway with no screen and no XWayland), a profile and a session bus of its own, for about
half a minute. The steps are `linux_wayland_extensions_host.py`, which runs on the host. The pictures go to
~/Library/Caches/OpenArcParity/linux-wayland-extensions. Needs `script/gpui_shell.sh linux-build`, and Sway, grim and wtype on
the host: installed, or unpacked under the folder OPENARC_WAYLAND_TOOLS names there.
"""

from __future__ import annotations

import os
import shlex
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOST = os.environ.get("OPENARC_DESKTOP_HOST", "wsl")
REPORT = Path.home() / "Library/Caches/OpenArcParity/linux-wayland-extensions"
WORK = "openarc-desktop/wayland-extensions"
TOOLS = os.environ.get("OPENARC_WAYLAND_TOOLS", "openarc-desktop/tools/verify-060/wayland/root/usr")


def play(scale: str, layout: str) -> int:
    command = shlex.join(["timeout", "150", "python3", f"{WORK}/linux_wayland_extensions_host.py", layout, WORK, TOOLS, scale])
    result = subprocess.run(["ssh", HOST, command], capture_output=True, text=True, timeout=180)
    print(result.stdout + result.stderr[-3000:], end="", flush=True)
    folder = REPORT / scale
    folder.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsync", "-a", "--delete", f"{HOST}:{WORK}/{scale}/pictures/", f"{folder}/"], check=False)
    return result.returncode


def main() -> int:
    options = dict(argument.lstrip("-").partition("=")[::2] for argument in sys.argv[1:])
    if unknown := set(options) - {"scale", "layout"}:
        sys.exit(f"unknown option {', '.join(sorted(unknown))}\n\n{__doc__}")
    subprocess.run(["ssh", HOST, f"mkdir -p {WORK}"], check=True)
    subprocess.run(["rsync", "-a", str(HERE / "linux_wayland_extensions_host.py"),
                    str(HERE.parent / "smoke_test/fixtures/extension"), str(HERE / "parity/pages/extension-store.html"),
                    *(str(HERE / "parity/pages" / name) for name in ("devices.html", "devices.js", "files.html")),
                    str(HERE / "fixtures/file_portal.py"), f"{HOST}:{WORK}/"], check=True)
    subprocess.run(["ssh", HOST, f"cp {WORK}/devices.* {WORK}/extension/"], check=True)
    scales = [options["scale"]] if "scale" in options else ["1", "2"]
    with ThreadPoolExecutor() as pool:
        failed = sum(code != 0 for code in pool.map(lambda scale: play(scale, options.get("layout", "openarc-desktop/linux")),
                                                    scales))
    print(f"{'FAILED' if failed else 'passed'}; pictures in {REPORT}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
