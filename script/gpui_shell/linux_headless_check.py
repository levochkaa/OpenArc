#!/usr/bin/env python3
"""Headless mode on the Linux build host (docs/headless.md): `openarc serve` started from a shell without a display,
driven with the `openarc` command line as an agent drives it, as `linux_check.py` checks the windowed app.

  script/gpui_shell/linux_headless_check.py                every step
  script/gpui_shell/linux_headless_check.py --no-account   without the account steps (no sync server, no Docker)
  script/gpui_shell/linux_headless_check.py --layout=PATH  a layout on the host other than the build's, such as an
                                                           installed copy

The report and the page's picture go to ~/Library/Caches/OpenArcParity/linux-headless.

The steps themselves are `linux_headless_host.py`, which runs on the host. The account steps sign in to OpenArc's own
sync server (Backend) started on the host for the run, with a mail sink that keeps the codes (parity/sync_server.sh,
on ports of its own); nothing reaches a real account. Needs `script/gpui_shell.sh linux-build`.
"""

from __future__ import annotations

import json
import os
import secrets
import shlex
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
HOST = os.environ.get("OPENARC_DESKTOP_HOST", "wsl")
REPORT = Path.home() / "Library/Caches/OpenArcParity/linux-headless"
# On the host, under its home folder.
BUILD_LAYOUT = "openarc-desktop/linux"
WORK = "openarc-desktop/headless-check"
LOCK = "openarc-desktop/.linux-check"
SYNC_DIR = "openarc-headless-sync"
SYNC_ENVIRONMENT = ("OPENARC_SYNC_SERVER_DATABASE=openarc-headless-sync-pg OPENARC_SYNC_SERVER_PORT=47770 "
                    "OPENARC_SYNC_SERVER_DATABASE_PORT=55434 OPENARC_SYNC_SERVER_MAIL_PORT=2527 "
                    "OPENARC_SYNC_SERVER_MAIL_SINK=openarc-headless-mail-sink")


def ssh(command: str, check: bool = True, timeout: int = 300, stdin: str | None = None) -> str:
    result = subprocess.run(["ssh", HOST, command], capture_output=True, text=True, timeout=timeout, input=stdin)
    if check and result.returncode != 0:
        raise RuntimeError(f"{command[:120]}: {result.stderr.strip()[:400]}")
    return result.stdout


def start_sync_server() -> None:
    print("Starting the run's sync server on the host …", flush=True)
    ssh(f"mkdir -p {SYNC_DIR}/Core")
    subprocess.run(["rsync", "-a", "--delete", "--exclude", "target", "--exclude", "node_modules", "--exclude", ".env",
                    str(ROOT / "Backend"), str(HERE / "parity" / "sync_server.sh"), f"{HOST}:{SYNC_DIR}/"],
                   check=True, timeout=300)
    subprocess.run(["rsync", "-a", "--delete", "--exclude", "target", str(ROOT / "Core" / "openarc-sync-protocol"),
                    f"{HOST}:{SYNC_DIR}/Core/"], check=True, timeout=300)
    ssh(f"{SYNC_ENVIRONMENT} {SYNC_DIR}/sync_server.sh start", timeout=1800)


def main() -> int:
    arguments = sys.argv[1:]
    account = "--no-account" not in arguments
    layout = next((argument.split("=", 1)[1] for argument in arguments if argument.startswith("--layout=")), None)
    steps = [argument for argument in arguments if not argument.startswith("--")]
    home = ssh("echo $HOME").strip()
    token = "headless-" + secrets.token_hex(16)
    # The build's layout is shared with the other checks and the next build: one of them at a time.
    reserved = layout is None
    if reserved:
        taken = ssh(f"(set -C; printf %s {token} > {LOCK}) 2>/dev/null && echo reserved || cat {LOCK}", check=False)
        if taken.strip() != "reserved":
            print(f"The Linux layout is reserved by another run ({taken.strip() or 'unreadable'}).", file=sys.stderr)
            return 2
    try:
        if account:
            start_sync_server()
        host_script = (HERE / "linux_headless_host.py").read_text()
        command = shlex.join(["env", "-u", "DISPLAY", "-u", "WAYLAND_DISPLAY", "python3", "-",
                              layout or f"{home}/{BUILD_LAYOUT}", f"{home}/{WORK}",
                              f"{home}/{SYNC_DIR}" if account else "", *steps])
        # The steps' progress comes on standard error as they run; the report is the last line of standard output.
        script = f"{command} <<'OPENARC_HEADLESS_CHECK'\n{host_script}\nOPENARC_HEADLESS_CHECK"
        run = subprocess.run(["ssh", HOST, script], stdout=subprocess.PIPE, text=True, timeout=3600)
        try:
            report = json.loads(run.stdout.strip().splitlines()[-1])
        except (IndexError, ValueError):
            print(f"The host's steps ended without a report (exit {run.returncode}).", file=sys.stderr)
            return 1
    finally:
        if account:
            ssh(f"{SYNC_ENVIRONMENT} {SYNC_DIR}/sync_server.sh stop", check=False)
        if reserved:
            ssh(f'[ "$(cat {LOCK} 2>/dev/null)" = {token} ] && rm -f {LOCK}', check=False)
    REPORT.mkdir(parents=True, exist_ok=True)
    (REPORT / "report.json").write_text(json.dumps(report, indent=2))
    subprocess.run(["scp", "-q", f"{HOST}:{WORK}/page.png", str(REPORT / "page.png")], check=False, timeout=120)
    failed = [result for result in report["results"] if not result["ok"]]
    print(f"\n{len(report['results']) - len(failed)} of {len(report['results'])} steps passed; "
          f"the report and the page's picture are in {REPORT}")
    for result in failed:
        print(f"FAILED {result['name']}: {result['problem']}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
