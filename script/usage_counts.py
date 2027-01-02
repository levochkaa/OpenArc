#!/usr/bin/env python3
"""Daily counts of downloads and update checks by platform, from the server's access log, and the apps' usage marks.

Files go out through a CDN that counts nothing for us, and the log keeps only its last hours, so the server
counts every hour and keeps the totals of each UTC day.

  usage_counts.py count     on the server, from openarc-usage.timer: reads what the log gained since the last run
  usage_counts.py report    prints the server's table, --csv as it is stored
  usage_counts.py marks     prints the copies in use: the apps' usage marks (docs/usage-marks.md) from the database
  usage_counts.py install   puts this script and its timer on the server

`report`, `marks` and `install` take the server's SSH destination from OPENARC_REPO_HOST and its key, if any, from
OPENARC_REPO_SSH_KEY. What is counted: docs/releasing.md, "Counting downloads".

No address is stored. To count an address once a day, the state holds a keyed hash of it, and the key and the
hashes go as soon as the day is over.
"""

from __future__ import annotations

import argparse
import csv
import datetime as dt
import gzip
import hashlib
import hmac
import io
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import shlex
import subprocess
import sys
import time

LOG = Path("/var/log/caddy/openarc.log")
STATE = Path("/var/lib/openarc-usage")
API_HOSTS = {"api.openarcbrowser.app", "api.openarc.su"}
PLATFORMS = ("android", "macos", "windows", "linux")
# site: a browser took an installer. update: the app fetched its update. check: the app asked for a newer
# version. package: apt, dnf or Flatpak read our Linux repositories.
KINDS = ("site", "update", "check", "package")
FIELDS = ["day", "platform", "state", *(f"{kind}_{what}" for kind in KINDS for what in ("addresses", "requests"))]
# Lines written while a run reads stay for the next one.
SETTLING = 5

DOWNLOAD = re.compile(r"/(?:downloads|v1/releases/assets/\d+)/([^/?]+)$")
FEED = re.compile(r"/v1/desktop/(windows|linux)/\w+\.json$")
INSTALLER = re.compile(r"\.(?:apk|dmg|exe|msi|appimage|deb|rpm)$", re.IGNORECASE)
# Updates also come as Sparkle's archives and deltas.
UPDATE = re.compile(r"\.(?:apk|dmg|exe|msi|appimage|deb|rpm|zip|delta)$", re.IGNORECASE)
ROBOT = re.compile(r"compatible;|bot\b|crawl|spider|preview|headless|externalads", re.IGNORECASE)
PACKAGES = re.compile(r"APT-HTTP|libdnf|^dnf|Flatpak|libostree", re.IGNORECASE)


def platform_of(name: str) -> str:
    name = name.lower()
    if name.endswith(".apk"):
        return "android"
    if name.startswith("openarc-windows-") or name.endswith((".exe", ".msi")):
        return "windows"
    if name.startswith("openarc-linux-") or name.endswith((".appimage", ".deb", ".rpm")):
        return "linux"
    return "macos"


def classify(entry: dict) -> tuple[str, str] | None:
    """The platform and kind a log line counts for, or None."""
    request = entry["request"]
    if request["host"] not in API_HOSTS or request["method"] != "GET" or not 200 <= entry["status"] < 400:
        return None
    path, _, query = request["uri"].partition("?")
    agent = (request.get("headers", {}).get("User-Agent") or [""])[0]
    is_app = agent == "OpenArc" or agent.startswith("OpenArc/")
    if path == "/appcast.xml":
        return ("macos", "check") if is_app and "Sparkle/" in agent else None
    if feed := FEED.match(path):
        return (feed[1], "check") if is_app else None
    if path == "/v1/releases":
        # The Mac, Windows and Linux apps have feeds of their own; this list is the Android app's.
        return ("android", "check") if is_app and "limit=20" in query.split("&") else None
    if path.startswith("/linux/"):
        return ("linux", "package") if PACKAGES.search(agent) else None
    if download := DOWNLOAD.match(path):
        name = download[1]
        if is_app:
            return (platform_of(name), "update") if UPDATE.search(name) else None
        if agent.startswith("Mozilla/5.0 (") and not ROBOT.search(agent):
            return (platform_of(name), "site") if INSTALLER.search(name) else None
    return None


def network(address: str) -> str:
    """One device moves through the addresses of its IPv6 /64."""
    ip = ipaddress.ip_address(address)
    if ip.version == 6 and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    return str(ip) if ip.version == 4 else str(ipaddress.ip_network((ip, 64), strict=False))


def day_of(stamp: float) -> str:
    return dt.datetime.fromtimestamp(stamp, dt.timezone.utc).strftime("%Y-%m-%d")


def log_files(log: Path, since: float) -> list[Path]:
    """The log and its rolled parts from the one that holds `since` on, oldest first.

    The last part that ended before `since` comes too: it shows that nothing between the two was dropped."""
    parts = {}
    for path in log.parent.glob(f"{log.stem}-*{log.suffix}*"):
        if path.name.endswith((log.suffix, f"{log.suffix}.gz")):
            # While a part is being compressed both files are there; the plain one is whole.
            name = path.name.removesuffix(".gz")
            if name not in parts or path.suffix != ".gz":
                parts[name] = path
    rolled = [parts[name] for name in sorted(parts)]
    ended = sum(part.stat().st_mtime < since for part in rolled)
    return [*rolled[max(0, ended - 1):], log]


def read_entries(path: Path):
    with gzip.open(path, "rt", errors="replace") if path.suffix == ".gz" else path.open(errors="replace") as lines:
        for line in lines:
            try:
                entry = json.loads(line)
            except ValueError:
                continue
            if isinstance(entry, dict) and "request" in entry and "ts" in entry:
                yield entry


def new_day(is_whole: bool) -> dict:
    return {"key": secrets.token_hex(32), "whole": is_whole, "requests": {}, "addresses": {}}


def count(state: dict, log: Path, now: float) -> dict:
    """The state after the log's lines between the last run and `now`. Leaves `state` as it was."""
    state = json.loads(json.dumps(state)) or {"cursor": 0, "open": {}, "closed": []}
    cursor, until = state["cursor"], now - SETTLING
    days, seen, oldest = state["open"], {}, None
    for path in log_files(log, cursor):
        for entry in read_entries(path):
            stamp = entry["ts"]
            oldest = stamp if oldest is None else min(oldest, stamp)
            if not cursor < stamp <= until:
                continue
            found = classify(entry)
            if not found:
                continue
            day = day_of(stamp)
            if day not in days:
                days[day] = new_day(True)
            key = "/".join(found)
            days[day]["requests"][key] = days[day]["requests"].get(key, 0) + 1
            hashes = seen.setdefault((day, key), set(days[day]["addresses"].get(key, [])))
            address = network(entry["request"]["client_ip"])
            hashes.add(hmac.new(bytes.fromhex(days[day]["key"]), address.encode(), hashlib.sha256).hexdigest()[:24])
    for (day, key), hashes in seen.items():
        days[day]["addresses"][key] = sorted(hashes)
    # Every day since the last run gets its rows, also one without a single request.
    first = cursor or oldest or until
    for number in range(int(first // 86400), int(until // 86400) + 1):
        days.setdefault(day_of(number * 86400), new_day(True))
    # What the log dropped before this run read it is lost: say so on each day it touches.
    if oldest is not None and oldest > first or not cursor:
        end = oldest if oldest is not None else until
        for day in days:
            if day_of(first) <= day <= day_of(end):
                days[day]["whole"] = False
    for day in sorted(days):
        if day < day_of(until):
            state["closed"] += rows(day, days[day], "whole" if days[day]["whole"] else "partial")
            del days[day]
    state["cursor"] = until
    return state


def rows(day: str, counts: dict, label: str) -> list[dict]:
    result = []
    for platform in PLATFORMS:
        row = {"day": day, "platform": platform, "state": label}
        for kind in KINDS:
            key = f"{platform}/{kind}"
            row[f"{kind}_addresses"] = len(counts["addresses"].get(key, []))
            row[f"{kind}_requests"] = counts["requests"].get(key, 0)
        result.append(row)
    return result


def table(state: dict) -> str:
    out = io.StringIO()
    writer = csv.DictWriter(out, FIELDS, lineterminator="\n")
    writer.writeheader()
    writer.writerows(state["closed"])
    for day in sorted(state["open"]):
        writer.writerows(rows(day, state["open"][day], "open"))
    return out.getvalue()


def replace(path: Path, text: str) -> None:
    draft = path.with_suffix(".new")
    with draft.open("w") as file:
        file.write(text)
        file.flush()
        os.fsync(file.fileno())
    draft.replace(path)


def command_count(args: argparse.Namespace) -> None:
    saved = args.state / "state.json"
    state = json.loads(saved.read_text()) if saved.exists() else {}
    for attempt in range(3):
        try:
            state = count(state, args.log, time.time())
            break
        except (FileNotFoundError, EOFError, gzip.BadGzipFile):
            # Caddy rolled or compressed a part meanwhile. Nothing was saved yet.
            if attempt == 2:
                raise
            time.sleep(5)
    replace(saved, json.dumps(state))
    replace(args.state / "daily.csv", table(state))


def ssh() -> list[str]:
    host = os.environ.get("OPENARC_REPO_HOST")
    if not host:
        sys.exit("error: OPENARC_REPO_HOST is the server's SSH destination")
    key = os.environ.get("OPENARC_REPO_SSH_KEY")
    return ["ssh", *(["-i", key] if key else []), host]


def command_report(args: argparse.Namespace) -> None:
    text = subprocess.run([*ssh(), f"cat {STATE}/daily.csv"], check=True, capture_output=True, text=True).stdout
    if args.csv:
        print(text, end="")
        return
    print(f"{'day':<11}{'platform':<9}{'site':>12}{'update':>12}{'check':>12}{'package':>12}  addresses / requests")
    for row in csv.DictReader(io.StringIO(text)):
        cells = "".join(f"{row[f'{kind}_addresses']} / {row[f'{kind}_requests']}".rjust(12) for kind in KINDS)
        print(f"{row['day']:<11}{row['platform']:<9}{cells}{'' if row['state'] == 'whole' else '  ' + row['state']}")


# Marks say "first of this week" and "first of this month", so a week's or a month's copies are the sum of its days.
MARKS = {
    "Copies in use and new ones by day": """
        SELECT day, platform, sum(count) FILTER (WHERE measure = 'day') AS in_use,
            coalesce(sum(count) FILTER (WHERE measure = 'new'), 0) AS new
        FROM usage_counts WHERE day > current_date - 14 GROUP BY 1, 2 ORDER BY 1, 2""",
    "Copies in use by week (from Monday)": """
        SELECT date_trunc('week', day)::date AS week, platform, sum(count) AS in_use
        FROM usage_counts WHERE measure = 'week' AND day > current_date - 84 GROUP BY 1, 2 ORDER BY 1, 2""",
    "Copies in use by month": """
        SELECT to_char(day, 'YYYY-MM') AS month, platform, sum(count) AS in_use
        FROM usage_counts WHERE measure = 'month' GROUP BY 1, 2 ORDER BY 1, 2""",
    "Who comes back: copies in use by week of installation": """
        SELECT label AS installed, date_trunc('week', day)::date AS week, sum(count) AS in_use
        FROM usage_counts WHERE measure = 'cohort' AND day > current_date - 84 GROUP BY 1, 2 ORDER BY 1, 2""",
    "Versions in use yesterday": """
        SELECT platform, label AS version, sum(count) AS in_use
        FROM usage_counts WHERE measure = 'version' AND day = current_date - 1 GROUP BY 1, 2 ORDER BY 1, 3 DESC""",
}


def command_marks(_: argparse.Namespace) -> None:
    queries = "\n".join(f"\\echo '{title}'\n{query};" for title, query in MARKS.items())
    command = "cd /home/agent/openarc && docker compose exec -T postgres psql -U openarc -v ON_ERROR_STOP=1 -P footer=off"
    subprocess.run([*ssh(), command], check=True, input=queries.encode())


def command_install(_: argparse.Namespace) -> None:
    here = Path(__file__).resolve().parent
    files = {
        here / "usage_counts.py": ("/usr/local/lib/openarc-usage/usage_counts.py", "755"),
        here / "automation/openarc-usage.service": ("/etc/systemd/system/openarc-usage.service", "644"),
        here / "automation/openarc-usage.timer": ("/etc/systemd/system/openarc-usage.timer", "644"),
    }
    for source, (target, mode) in files.items():
        path = shlex.quote(target)
        command = f"mkdir -p $(dirname {path}) && cat > {path}.new && chmod {mode} {path}.new && mv {path}.new {path}"
        subprocess.run([*ssh(), command], check=True, input=source.read_bytes())
    subprocess.run([*ssh(), "systemctl daemon-reload && systemctl enable --now openarc-usage.timer"
                    " && systemctl start openarc-usage.service"], check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(required=True)
    counting = commands.add_parser("count", help="read the log on the server")
    counting.add_argument("--log", type=Path, default=LOG)
    counting.add_argument("--state", type=Path, default=STATE)
    counting.set_defaults(run=command_count)
    report = commands.add_parser("report", help="print the server's table")
    report.add_argument("--csv", action="store_true")
    report.set_defaults(run=command_report)
    commands.add_parser("marks", help="print the copies in use").set_defaults(run=command_marks)
    commands.add_parser("install", help="put the counter on the server").set_defaults(run=command_install)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
