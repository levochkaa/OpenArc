"""Exercise HTML form popups on a private, single-output Sway session."""
import argparse
import json
import os
import subprocess
import time
from pathlib import Path


def check(pid, folder):
    env = os.environ
    if pid <= 1 or env.get("DISPLAY") or not env.get("WAYLAND_DISPLAY") or not env.get("OPENARC_DATA_DIR"):
        raise RuntimeError("expected an isolated native Wayland run")
    runtime = Path(env["XDG_RUNTIME_DIR"]).resolve()
    if Path(env["SWAYSOCK"]).resolve().parent != runtime:
        raise RuntimeError("expected the test compositor's socket")
    # Chromium may overwrite its initial environment to display a process title.
    # Verify the open files and the focused toplevel before sending any input.
    profile = Path(env["OPENARC_DATA_DIR"]).resolve(strict=True)
    if not any(profile in entry.resolve().parents for entry in Path(f"/proc/{pid}/fd").iterdir()):
        raise RuntimeError("no open file under the private browser profile")

    def sway(*args):
        return json.loads(subprocess.check_output(["swaymsg", "-r", *args]))

    outputs = [output for output in sway("-t", "get_outputs") if output["active"]]
    if len(outputs) != 1:
        raise RuntimeError("use a single test output")
    output = outputs[0]
    scale = output["scale"]

    def focus(node):
        if node["focused"]:
            return node
        return next((match for child in node["nodes"] + node["floating_nodes"] if (match := focus(child))), None)

    def check_focus():
        window = focus(sway("-t", "get_tree"))
        if not window or window.get("pid") != pid or window.get("shell") != "xdg_shell":
            raise RuntimeError("the browser is not the active native Wayland client")

    def key(name):
        check_focus()
        subprocess.run(["wtype", "-k", name], check=True)

    def shot(name):
        time.sleep(0.6)
        check_focus()
        raw = subprocess.check_output(["grim", "-t", "ppm", "-"])
        magic, size, depth, pixels = raw.split(b"\n", 3)
        width, height = map(int, size.split())
        if magic != b"P6" or depth != b"255" or len(pixels) != width * height * 3:
            raise RuntimeError("unexpected grim raster")
        subprocess.run(["grim", str(folder / f"{name}.png")], check=True)
        return pixels, width

    def first(image, rgb):
        data, width = image
        pos = data.find(bytes.fromhex(rgb) * 20)
        while pos >= 0 and pos % 3:
            pos = data.find(bytes.fromhex(rgb) * 20, pos + 1)
        if pos < 0:
            return None
        row, column = divmod(pos // 3, width)
        return column, row

    folder.mkdir(parents=True, exist_ok=True)
    start = shot("start")
    origin = first(start, "204060")
    if origin is None or start[1] - origin[0] < 1060 * scale:
        raise RuntimeError("load fixtures/wayland-forms.html with at least 1060 CSS px of page width")
    # The first scan line starts inside the rounded top-left corner.
    pixels, width = start
    scan = width * 3
    line = (origin[1] + round(30 * scale)) * scan
    x0 = pixels[line : line + scan].find(bytes.fromhex("204060") * 20)
    if x0 < 0 or x0 % 3:
        raise RuntimeError("cannot locate the left page edge")
    origin = x0 // 3, origin[1]
    for x in (120, 900):
        key("Tab")
        key("space")
        opened = shot(f"open-{x}")
        cyan, pink = first(opened, "00ffff"), first(opened, "ff00ff")
        if cyan is None or pink is None:
            raise RuntimeError(f"no popup at {x}")
        left = (cyan[0] - origin[0]) / scale
        top = (2 * cyan[1] - pink[1] - origin[1]) / scale
        print(f"{scale}× select {x},100 opened at {left:.1f},{top:.1f}", flush=True)
        if abs(left - x) > 3 or abs(top - 100) > 3:
            raise RuntimeError("popup outside its anchor")
        if x == 120:
            key("Escape")
        else:
            key("Down")
            key("Down")
            key("Return")
        closed = shot(f"closed-{x}")
        if first(closed, "ff00ff"):
            raise RuntimeError("popup stayed visible")
        if x == 900 and not first(closed, "4141af"):
            raise RuntimeError("selected item did not reach the page")
    if not first(start, "8eff17"):
        raise RuntimeError("unexpected logical screen size")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    check(args.pid, args.folder)
