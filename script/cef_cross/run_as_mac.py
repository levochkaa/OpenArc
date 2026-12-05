#!/usr/bin/env python3
"""Runs a CEF tool as if on an arm64 Mac (or, with --platform win, on x64 Windows), for a cross build on Linux.

Usage: run_as_mac.py [--platform win] CEF_DIR TOOL.py [ARGS...]

TOOL.py is a script in CEF_DIR/tools, such as gclient_hook.py (version headers,
patches, gn gen) or make_distrib.py. Both pick the target from the host
platform, so the platform is reported as darwin/arm64 or win32/AMD64.
"""

import os
import platform
import runpy
import sys

target = "mac"
if sys.argv[1] == "--platform":
    target = sys.argv[2]
    del sys.argv[1:3]
cef_dir = os.path.abspath(sys.argv[1])
tools = os.path.join(cef_dir, "tools")
script = os.path.join(tools, sys.argv[2])
if target == "win":
    # depot_tools' subprocess2 runs commands through a shell on "win32", which on Linux starts a bare Python
    # instead of the script: processes start with the real platform, the tool's own logic sees Windows.
    sys.path.insert(0, tools)
    import gclient_util  # noqa: F401  (puts depot_tools on the path)
    import subprocess2

    real_platform = sys.platform
    popen_init = subprocess2.Popen.__init__

    def init_on_real_platform(self, *args, **kwargs):
        spoofed, sys.platform = sys.platform, real_platform
        try:
            popen_init(self, *args, **kwargs)
        finally:
            sys.platform = spoofed

    subprocess2.Popen.__init__ = init_on_real_platform
    sys.platform = "win32"
    platform.machine = lambda: "AMD64"
else:
    sys.platform = "darwin"
    platform.machine = lambda: "arm64"
os.chdir(cef_dir if sys.argv[2] == "gclient_hook.py" else tools)
sys.path.insert(0, tools)
sys.argv = [script] + sys.argv[3:]
runpy.run_path(script, run_name="__main__")
