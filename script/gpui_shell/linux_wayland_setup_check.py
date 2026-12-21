"""Check a fresh --show-onboarding launch inside a private, headless Sway session."""

import argparse
import json
import os
import subprocess
import time
from pathlib import Path


def toplevels(node, pid):
    if node.get("pid") == pid:
        yield node
    for child in node["nodes"] + node["floating_nodes"]:
        yield from toplevels(child, pid)


def check(pid, output):
    if pid <= 1:
        raise RuntimeError("invalid test browser PID")
    if os.environ.get("DISPLAY") or not os.environ.get("WAYLAND_DISPLAY"):
        raise RuntimeError("run in the test compositor without XWayland")
    runtime = Path(os.environ["XDG_RUNTIME_DIR"]).resolve()
    if Path(os.environ["SWAYSOCK"]).resolve().parent != runtime or not os.environ.get("OPENARC_DATA_DIR"):
        raise RuntimeError("expected a private Sway socket and a test profile")

    def snapshot(name, previous=None):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            tree = json.loads(subprocess.check_output(["swaymsg", "-r", "-t", "get_tree"]))
            windows = list(toplevels(tree, pid))
            # After dismissal the compositor may retain the old buffer until the new one is ready.
            # The dialog must never be tiled alongside the page, including during this handoff.
            for window in windows:
                if window.get("shell") != "xdg_shell":
                    raise RuntimeError(f"{name}: expected a native Wayland window")
                if (previous is None or window["id"] == previous) and window["type"] != "floating_con":
                    raise RuntimeError(f"{name}: setup was tiled")
            if sum(w["id"] != previous for w in windows) > 1:
                raise RuntimeError(f"{name}: unexpected extra window, found {[w['id'] for w in windows]}")
            if len(windows) == 1:
                window = windows[0]
                if window["id"] != previous and window.get("visible") and window.get("focused"):
                    (output / f"{name}.json").write_text(json.dumps(tree, indent=2))
                    subprocess.run(["grim", str(output / f"{name}.png")], check=True)
                    return window["id"]
            time.sleep(0.1)
        raise RuntimeError(f"{name}: no new, focused browser window")

    output.mkdir(parents=True, exist_ok=True)
    first = snapshot("welcome")
    # Wait past the initial configure of the main window. It must still have no buffer on screen.
    time.sleep(1)
    if snapshot("setup") != first:
        raise RuntimeError("the setup window disappeared before dismissal")
    subprocess.run(["swaymsg", "-q", f"[con_id={first}] kill"], check=True)
    main = snapshot("browser", first)
    # A focused toplevel can precede the compositor's first presentation.
    time.sleep(1)
    if snapshot("presented", first) != main:
        raise RuntimeError("the browser window was replaced on first display")
    print(f"Only setup ({first}) was mapped, then only the browser ({main}).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int, help="PID of the isolated test browser")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    check(args.pid, args.output)
