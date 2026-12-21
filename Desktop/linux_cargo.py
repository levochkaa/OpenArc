"""Build the Linux shell with the Wayland EGL fix for wgpu-hal 31.0.1."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def patched_hal():
    host = next(line.split()[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True).splitlines() if line.startswith("host:"))
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", host]))
    hal, = [p for p in metadata["packages"] if p["name"] == "wgpu-hal"]
    if hal["version"] != "31.0.1":
        sys.exit("Review wayland-egl.patch for wgpu-hal " + hal["version"])
    source = Path(hal["manifest_path"]).parent
    patch = Path(__file__).with_name("wayland-egl.patch").read_bytes()
    # Cargo's path override leaves the registry and Cargo.lock untouched.
    cache = Path(metadata["target_directory"]) / "wayland-egl"
    cache.mkdir(parents=True, exist_ok=True)
    dest = cache / hashlib.sha256(patch).hexdigest()
    if not dest.is_dir():
        with tempfile.TemporaryDirectory(dir=cache) as tmp:
            copy = Path(tmp) / "wgpu-hal"
            shutil.copytree(source, copy)
            subprocess.run(["patch", "-s", "-p1", "-F0"], cwd=copy, input=patch, check=True)
            try:
                copy.rename(dest)
            except OSError:
                if not dest.is_dir():
                    raise
    return dest


if __name__ == "__main__":
    os.chdir(Path(__file__).resolve().parent)
    config = "paths = " + json.dumps([str(patched_hal())])
    os.execvp("cargo", ["cargo", "--config", config, *sys.argv[1:]])
