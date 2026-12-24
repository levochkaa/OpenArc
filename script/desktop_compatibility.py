#!/usr/bin/env python3
"""Turn archived OpenArc desktop reports into a long-form compatibility matrix."""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import re
import sys
from pathlib import Path

SYSTEM_ENGINE = {"macos": "webkit", "windows": "webview2", "linux": "webkitgtk"}
# Keep these rows even when every run is filtered or stops early.
COMMON = {
    "window", "favorite-select", "select-pinned", "select-temporary", "command-bar",
    "command-bar-typed", "command-bar-closed", "pinned-away-loaded", "folder-collapse",
    "folder-expand", "reload", "find-typed", "find-closed", "sidebar-hide", "sidebar-show",
    "next-space", "previous-space", "next-tab", "close-tab", "downloads", "library-open",
    "find-matches", "blocker", "sandbox", "download", "dialog-answered", "page-menu",
    "profile-space-storage", "page-load-js-navigation", "plugins", "close-button-press",
    "split-add", "address-left-click", "address-right-click", "address-toolbar-click",
    "address-hidden-location", "address-submit",
}
# Keep the runner's original name in 'check' even when several suites cover one feature.
SMOKE_NAMES = {"find-in-page": "find-matches", "built-in-blocker": "blocker"}
LADYBIRD_NAMES = {
    "find": "find-matches", "find-closed": "find-matches-closed",
    "context-menu": "page-menu", "context-menu-closed": "page-menu-closed",
    "shortcut": "page-shortcut", "shortcut-closed": "page-shortcut-closed",
    "switch": "ladybird-switch", "back": "ladybird-back",
}
PANES = {"settings-" + pane for pane in (
    "accounts", "general", "appearance", "tabs", "search", "links", "profiles", "passwords", "privacy", "max", "chat",
    "plugins", "shortcuts", "advanced"
)}
FIELDS = ("id", "platform", "version", "arch", "ui", "engine", "mode", "build", "kind")


def required(obj, key):
    if not isinstance(obj, dict) or not isinstance(obj.get(key), str) or not obj[key].strip():
        raise ValueError(f"missing or empty {key}")
    return obj[key]


def validate(run):
    for field in FIELDS:
        required(run, field)
    platform, engine, kind = run["platform"], run["engine"], run["kind"]
    if platform not in SYSTEM_ENGINE or run["arch"] not in ("arm64", "x86_64"):
        raise ValueError("invalid platform or architecture")
    engines = ("bundle",) if kind == "build" else ("chrome", "ladybird", SYSTEM_ENGINE[platform])
    if engine not in engines:
        raise ValueError(f"invalid engine for {platform}")
    if run["ui"] not in (("appkit", "gpui", "appkit+gpui") if platform == "macos" else ("gpui",)):
        raise ValueError(f"invalid UI for {platform}")
    if kind == "build":
        if run["mode"] != "build-only" or platform not in ("macos", "windows"):
            raise ValueError("build requires a Mac or Windows build-only log")
    elif run["mode"] not in ("native", "emulated"):
        raise ValueError("runtime checks require native or emulated mode")
    if kind == "skip":
        required(run, "reason")
        if "source" in run:
            raise ValueError("skip cannot discard a report")
    elif kind == "ui":
        if platform != "macos" or run["ui"] not in ("gpui", "appkit+gpui"):
            raise ValueError("UI comparisons require a Mac GPUI run or a historical Mac AppKit and GPUI pair")
    elif kind == "smoke":
        if platform != "macos" or run["ui"] == "appkit+gpui":
            raise ValueError("smoke requires one Mac UI")
    elif kind == "desktop":
        if platform == "macos":
            raise ValueError("desktop requires Windows or Linux")
    elif kind != "build":
        raise ValueError(f"unknown report kind {kind}")


def ui_result(step):
    problems = [key for key in step if key.endswith("_problem") and step[key]]
    # screen_problem includes suppressed attention requests, even on a clean run.
    if any(key != "screen_problem" for key in problems):
        return "fail", ", ".join(problems)
    skips = [key for key in step if key == "skipped" or key.endswith("_skipped")]
    if skips:
        return "skip", ", ".join(f"{key}: {required(step, key)}" for key in skips)
    diff = step.get("differs")
    if type(diff) not in (int, float) or not math.isfinite(diff) or diff < 0:
        raise ValueError("expected UI difference or skip")
    notes = [f"differs={diff}", *problems]
    if "motion" in step:
        notes.append("inspect timing and curve")
    mismatches = [key for key in ("menu_missing", "menu_extra", "frames_differ", "titles_differ",
                                   "answers_differ") if step.get(key)]
    if mismatches:
        return "fail", ", ".join(notes + mismatches)
    # A zero can be a placeholder. Even a close pixel match needs a person to check the state.
    return "review", ", ".join(notes)


def smoke_result(run, step):
    status = required(step, "status")
    if status not in ("pass", "warn", "fail", "skip"):
        raise ValueError(f"invalid smoke status {status}")
    if step["name"] == "extension-popup" and status == "pass":
        # Older runners recorded a successful tab query even if Escape left the popup open.
        details = step.get("details") or {}
        closed = details.get("closed_on_escape")
        received = details.get("shell_received_escape")
        if closed is False or received is False:
            return "fail", "Escape did not close the extension popup"
        if closed is not True or received is not True:
            return "review", "extension popup dismissal by Escape not confirmed"
    if step["name"] == "architecture" and status == "pass":
        details = step["details"]
        wanted, host = required(details, "wanted"), required(details, "host")
        if wanted != run["arch"] or (wanted == host) != (run["mode"] == "native"):
            raise ValueError("architecture evidence contradicts run metadata")
    return status, required(step, "evidence") if status != "pass" else ""


def desktop_results(run, steps):
    engine = run["engine"]
    system = engine == SYSTEM_ENGINE[run["platform"]]
    active = engine if engine == "chrome" else None
    captures = set(PANES)
    if system:
        captures.add("zoom-reset")
        if run["platform"] == "windows":
            captures.update(("print", "print-cancelled"))
    for step in steps:
        name = required(step, "name")
        ok, problems = step["ok"], step["problems"]
        if type(ok) is not bool or not isinstance(problems, list) or ok == bool(problems):
            raise ValueError(f"inconsistent desktop result for {name}")
        webview_step = name.startswith("webview-") or name in ("switch-to-chromium", "switch-back")
        if ((system and name.startswith("ladybird-")) or (not system and webview_step)
                or (engine == "ladybird" and name == "ladybird-back")):
            raise ValueError(f"{name} contradicts launch engine {engine}")

        target, scenario = engine, name
        if name.startswith("ladybird-") and name != "ladybird-back":
            target = "ladybird"
            short = name.removeprefix("ladybird-")
            scenario = LADYBIRD_NAMES.get(short, short)
        elif name == "switch-to-chromium":
            target = "chrome"
        elif system:
            scenario = {"shortcut-from-page": "page-shortcut", "shortcut-closed": "page-shortcut-closed"}.get(name, name)

        # The Windows page shortcut fixture calls verify_engine on the visible page before sending input.
        # A direct Ladybird run omits the switch. Its page check asserts the engine of the visible tab.
        if (name in ("ladybird-switch", "ladybird-back", "webview-active", "switch-to-chromium", "switch-back")
                or (run["platform"] == "windows" and name == "page-key-open")
                or (engine == "ladybird" and name == "ladybird-page")):
            active = target if ok else None
        if not ok:
            status, reason = "fail", " | ".join(problems)
        elif target != active:
            status, reason = "review", "engine switch or activation unconfirmed"
        elif name in captures:
            status, reason = "review", "capture without a state assertion"
        else:
            status, reason = "pass", ""
        yield target, scenario, name, status, reason


def build_result(run, data):
    lines = data.decode().strip().splitlines()
    if lines and lines[-1] == "exit 0":
        lines.pop()
    if run["platform"] == "windows":
        # Cargo may finish successfully for the build host. Require file(1) and sha256sum
        # for the same PE, and report only the architecture of the shell they inspected.
        target, machine = {"arm64": ("aarch64", "Aarch64"), "x86_64": ("x86_64", "x86-64")}[run["arch"]]
        prefix = f"target/{target}-pc-windows-msvc/"
        for i, line in enumerate(lines):
            path, _, info = line.partition(": ")
            if (path not in (prefix + "debug/openarc.exe", prefix + "release/openarc.exe")
                    or not info.startswith(f"PE32+ executable (GUI) {machine}, for MS Windows")):
                continue
            hashes = lines[i + 1:]
            if (hashes and re.fullmatch(r"[a-f0-9]{64}  " + re.escape(path), hashes[0])
                    and all(re.fullmatch(r"[a-f0-9]{64}  .+", item) for item in hashes)):
                return "shell-architecture", "built", line
        raise ValueError("missing matching Windows shell architecture and hash")
    last = lines[-1] if lines else ""
    if last in ("OpenArc Debug build succeeded", "OpenArc Release build succeeded"):
        return "build", "built", last
    # A completed app build can still have helpers or engines missing a slice.
    match = re.fullmatch(r"All [1-9]\d* Mach-O files in .+ are ([\w ]+)", last)
    if match and run["arch"] in match[1].split():
        return "bundle-architecture", "built", last
    if re.match(r"error: [1-9]\d* of \d+ Mach-O files in .+ lack an architecture of ", last):
        if any(f" has no {run['arch']} (it has" in line for line in lines):
            return "bundle-architecture", "fail", last
    raise ValueError("no build completion or matching architecture result")


def results(run, data):
    engine, kind = run["engine"], run["kind"]
    if kind == "build":
        name, status, reason = build_result(run, data)
        yield engine, name, name, status, reason
        return
    steps = json.loads(data)
    if kind == "smoke":
        if required(steps["facts"], "engine") != engine:
            raise ValueError("wrong smoke engine")
        steps = steps["checks"]
    if not isinstance(steps, list) or not steps:
        raise ValueError("expected a nonempty list of checks")
    if kind == "desktop":
        yield from desktop_results(run, steps)
        return
    wrong_arch = kind == "smoke" and any(
        required(step, "name") == "architecture" and step["status"] != "pass" for step in steps)
    for step in steps:
        name = required(step, "name")
        if kind == "ui":
            yield engine, name, name, *ui_result(step)
        else:
            status, reason = smoke_result(run, step)
            if wrong_arch and status == "pass":
                status, reason = "review", "architecture unconfirmed"
            yield engine, SMOKE_NAMES.get(name, name), name, status, reason


def matrix(manifest, root):
    runs = manifest["runs"]
    if not isinstance(runs, list) or not runs:
        raise ValueError("expected runs")
    scenarios = set(COMMON)
    columns = []
    seen = set()
    has_evidence = False
    for run in runs:
        validate(run)
        key = run["id"]
        if key in seen:
            raise ValueError(f"duplicate run {key}")
        seen.add(key)
        if run["kind"] == "skip":
            columns.append((run, "", "", {}))
            continue
        source = required(run, "source")
        data = (root / source).read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        by_engine = {}
        for index, (engine, scenario, name, status, reason) in enumerate(results(run, data)):
            cells = by_engine.setdefault(engine, {})
            if scenario in cells:
                raise ValueError(f"duplicate scenario {scenario} in {key} on {engine}")
            scenarios.add(scenario)
            fragment = {"smoke": f"#/checks/{index}", "build": ""}.get(run["kind"], f"#/{index}")
            cells[scenario] = (name, status, source + fragment, reason)
        for engine, cells in by_engine.items():
            columns.append(({**run, "engine": engine}, source, digest, cells))
            has_evidence = True
    if not has_evidence:
        raise ValueError("no evidence supplied")
    ordered = sorted(scenarios)
    for run, source, digest, cells in columns:
        metadata = {field: run[field] for field in FIELDS}
        metadata["profile"] = required(run, "profile") if "profile" in run else "unknown"
        missing = {"skip": run.get("reason"), "build": "build only, no runtime test"}.get(
            run["kind"], "scenario absent from this report for this engine")
        for scenario in ordered:
            check, status, artifact, reason = cells.get(scenario, ("", "skip", source, missing))
            yield {**metadata, "scenario": scenario, "check": check, "status": status,
                   "source": artifact, "sha256": digest, "reason": reason}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    args = parser.parse_args()
    try:
        rows = list(matrix(json.loads(args.manifest.read_bytes()), args.manifest.parent))
    except (ValueError, KeyError, OSError, TypeError) as error:
        parser.error(str(error))
    writer = csv.DictWriter(sys.stdout, fieldnames=rows[0], lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)


if __name__ == "__main__":
    main()
