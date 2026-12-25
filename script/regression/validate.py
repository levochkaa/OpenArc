#!/usr/bin/env python3
"""Validates the regression plan (`journeys.json` beside this file) and prints its coverage.

    script/regression/validate.py                       # the plan alone
    script/regression/validate.py CATALOGUE.jsonl        # also: every catalogue id is used exactly once
    script/regression/validate.py --plan OTHER.json      # another plan file (a draft, a part)
    script/regression/validate.py --no-checks            # do not look the named checks up in the repository
    script/regression/validate.py --markdown             # the coverage and p0 tables of docs/regression-journeys.md

Exit status: 0 when the plan holds, 1 when it is broken (every problem is printed first).

The catalogue of reports is not in the repository, so its path is an argument: one JSON object a line with `id`,
`status`, and `refs` (each with a `date`). With it the validator also checks `reported_dates` and that a report the
owner declined sits in a `p2` journey with the note "declined by the owner".

Standard library only. The README beside this file describes the fields.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

AREAS = (
    "window", "tabs", "pointer", "menus", "toolbar", "commandbar", "shortcuts", "split", "settings", "onboarding",
    "defaultbrowser", "updates", "sync", "downloads", "extensions", "media", "pages", "chat", "agents", "other",
    "l10n", "perf", "crash", "ios", "web",
)
PLATFORMS = ("macos-gpui", "windows", "linux", "ios", "ipados", "android", "web")
MOBILE = ("ios", "ipados", "android")
PRIORITIES = ("p0", "p1", "p2")
# What a person does. The last five are touch gestures, for `ios`, `ipados` and `android`.
ACTIONS = (
    "click", "right-click", "double-click", "hover", "move-away", "drag", "key", "type", "scroll", "launch",
    "relaunch", "resize", "wait", "command", "tap", "long-press", "swipe", "pinch", "rotate",
)
NEEDS = (
    "real-pointer", "real-keyboard", "screenshot", "geometry", "unit", "device", "network", "installer",
    "two-launches",
)
STATUSES = ("covered", "partly", "uncovered")
DECLINED_NOTE = "declined by the owner"
REQUIRED = (
    "id", "area", "title", "platforms", "priority", "preconditions", "steps", "expect", "needs", "sources",
    "reported_dates", "automated_by", "status",
)
OPTIONAL = ("why_synthetic_input_misses_it", "exercised_by", "note")
JOURNEY_ID = re.compile(r"[a-z0-9]+(-[a-z0-9]+)+")
# Scripts whose steps a check name may point into: `checks.py:sidebar-hide`.
STEP_SCRIPTS = {
    "checks.py": "script/gpui_shell/checks.py",
    "parity.py": "script/gpui_shell/parity.py",
    "windows_check.py": "script/gpui_shell/windows_check.py",
    "linux_check.py": "script/gpui_shell/linux_check.py",
    "smoke_test.py": "script/smoke_test.py",
}
# Journeys written as `openarc ui run` files, each named by its journey (`script/ui_journeys.py` plays them).
UI_JOURNEYS = "script/regression/journeys"
# The same for the iOS and Android apps, played by `script/mobile_journeys.py`.
MOBILE_JOURNEYS = f"{UI_JOURNEYS}/mobile"
# A step written for a journey carries the journey's id: `j-<journey id>`, or `j-<journey id>--<part>`.
JOURNEY_STEP = re.compile(r'"(j-([a-z0-9]+(?:-[a-z0-9]+)+)(?:--[a-z0-9]+(?:-[a-z0-9]+)*)?)"')


def is_text_list(value, allow_empty: bool = True) -> bool:
    return (
        isinstance(value, list)
        and all(isinstance(item, str) and item.strip() for item in value)
        and (allow_empty or bool(value))
    )


class CheckNames:
    """Looks a check name up in the repository: a step of a script, or a file of tests."""

    def __init__(self, root: Path):
        self.root = root
        self.sources: dict[str, str] = {}

    def source(self, relative: str) -> str | None:
        if relative not in self.sources:
            path = self.root / relative
            self.sources[relative] = path.read_text(encoding="utf-8", errors="replace") if path.is_file() else ""
        return self.sources[relative] or None

    def problem(self, name: str) -> str | None:
        script, _, step = name.partition(":")
        if script in STEP_SCRIPTS:
            if not step:
                return f"{name}: name the step, as {script}:<step>"
            source = self.source(STEP_SCRIPTS[script])
            if source is None:
                return f"{name}: {STEP_SCRIPTS[script]} is missing"
            # A step's name is a string of its own in the script; a name built from a prefix ends with `*`.
            wanted = step[:-1] if step.endswith("*") else step
            pattern = rf'"{re.escape(wanted)}' + ("" if step.endswith("*") else '"')
            if not re.search(pattern, source):
                return f"{name}: no step of that name in {STEP_SCRIPTS[script]}"
            return None
        path = name.split("::", 1)[0]
        if not (self.root / path).exists():
            return f"{name}: no such file in the repository"
        return None

    def journey_steps(self) -> list[tuple[str, str]]:
        """Every `j-…` step of the scripts and every `.ui` file, as (check name, journey id)."""
        found = [(f"{folder}/{path.name}", path.stem) for folder in (UI_JOURNEYS, MOBILE_JOURNEYS)
                 for path in sorted((self.root / folder).glob("*.ui"))]
        for script, relative in STEP_SCRIPTS.items():
            for step, journey in JOURNEY_STEP.findall(self.source(relative) or ""):
                found.append((f"{script}:{step}", journey))
        return found


def check_journey(journey, names: CheckNames | None) -> list[str]:
    """Problems with one journey's own fields."""
    if not isinstance(journey, dict):
        return ["a journey is not an object"]
    label = journey.get("id", "?")
    problems = []

    def bad(message: str) -> None:
        problems.append(f"{label}: {message}")

    for field in REQUIRED:
        if field not in journey:
            bad(f"no `{field}`")
    for field in journey:
        if field not in REQUIRED and field not in OPTIONAL:
            bad(f"unknown field `{field}`")
    if problems:
        return problems

    area = journey["area"]
    if area not in AREAS:
        bad(f"unknown area {area!r}")
    if not isinstance(label, str) or not JOURNEY_ID.fullmatch(label):
        bad("the id is not kebab-case")
    elif not label.startswith(f"{area}-"):
        bad(f"the id does not start with its area ({area}-)")
    if not isinstance(journey["title"], str) or not journey["title"].strip() or "\n" in journey["title"]:
        bad("the title is not one line")
    platforms = journey["platforms"]
    if not is_text_list(platforms, allow_empty=False) or len(set(platforms)) != len(platforms):
        bad("`platforms` is not a list of distinct names")
        platforms = []
    for platform in platforms:
        if platform not in PLATFORMS:
            bad(f"unknown platform {platform!r}")
    if journey["priority"] not in PRIORITIES:
        bad(f"unknown priority {journey['priority']!r}")
    if not is_text_list(journey["preconditions"]):
        bad("`preconditions` is not a list of strings")
    if not is_text_list(journey["expect"], allow_empty=False):
        bad("`expect` is not a list of results")

    steps = journey["steps"]
    if not isinstance(steps, list) or not steps:
        bad("no steps")
    else:
        for number, step in enumerate(steps, 1):
            if not isinstance(step, dict) or set(step) - {"do", "target", "detail"} or "do" not in step:
                bad(f"step {number} is not {{do, target, detail}}")
                continue
            if step["do"] not in ACTIONS:
                bad(f"step {number}: unknown action {step['do']!r}")
            if not all(isinstance(step.get(key, ""), str) for key in ("target", "detail")):
                bad(f"step {number}: target and detail are strings")
            if not (step.get("target") or step.get("detail")):
                bad(f"step {number} says neither what nor how")

    needs = journey["needs"]
    if not is_text_list(needs) or len(set(needs)) != len(needs):
        bad("`needs` is not a list of distinct names")
        needs = []
    for need in needs:
        if need not in NEEDS:
            bad(f"unknown need {need!r}")
    real = {"real-pointer", "real-keyboard"} & set(needs)
    why = journey.get("why_synthetic_input_misses_it")
    if real and not (isinstance(why, str) and why.strip()):
        bad("needs real input and gives no `why_synthetic_input_misses_it`")
    if not real and why is not None:
        bad("`why_synthetic_input_misses_it` without a real-input need")

    sources = journey["sources"]
    if not is_text_list(sources) or len(set(sources)) != len(sources):
        bad("`sources` is not a list of distinct ids")
    if not isinstance(journey["reported_dates"], int) or isinstance(journey["reported_dates"], bool) or \
            journey["reported_dates"] < 0:
        bad("`reported_dates` is not a count")
    if "note" in journey and not (isinstance(journey["note"], str) and journey["note"].strip()):
        bad("an empty `note`")
    if journey.get("note") == DECLINED_NOTE and journey["priority"] != "p2":
        bad("a declined journey is p2")

    status = journey["status"]
    automated = journey["automated_by"]
    exercised = journey.get("exercised_by", {})
    if not isinstance(status, dict) or set(status) != set(platforms):
        bad("`status` does not name exactly the journey's platforms")
        return problems
    for name, checks in (("automated_by", automated), ("exercised_by", exercised)):
        if not isinstance(checks, dict) or set(checks) - set(platforms) or \
                not all(is_text_list(found) for found in checks.values()):
            bad(f"`{name}` is not platform → list of check names, for the journey's platforms")
            return problems
    if set(automated) != set(platforms):
        bad("`automated_by` does not name exactly the journey's platforms")
    for platform in platforms:
        state = status[platform]
        right = automated.get(platform, [])
        touched = exercised.get(platform, [])
        if state not in STATUSES:
            bad(f"unknown status {state!r} on {platform}")
        elif state == "covered" and not right:
            bad(f"covered on {platform} with no check in `automated_by`")
        elif state == "partly" and not (right or touched):
            bad(f"partly on {platform} with no check in `automated_by` or `exercised_by`")
        elif state == "uncovered" and (right or touched):
            bad(f"uncovered on {platform} though checks are named")
        for check in right + touched:
            folder = MOBILE_JOURNEYS if platform in MOBILE else UI_JOURNEYS
            if check.endswith(".ui") and check != f"{folder}/{label}.ui":
                bad(f"{platform}: {check} plays another journey")
        if real and any(check.endswith(".ui") for check in right):
            bad(f"{platform}: a `.ui` file gives its input inside the app; list it in `exercised_by`")
        if names is not None:
            for check in right + touched:
                problem = names.problem(check)
                if problem:
                    bad(f"{platform}: {problem}")
    return problems


def check_plan(plan, names: CheckNames | None) -> list[str]:
    """Problems with the plan as a whole, without the catalogue."""
    if not isinstance(plan, dict) or not isinstance(plan.get("journeys"), list):
        return ["the plan is not {version, journeys, not_testable}"]
    problems = []
    if plan.get("version") != 1:
        problems.append("`version` is not 1")
    for key in plan:
        if key not in ("version", "journeys", "not_testable"):
            problems.append(f"unknown top-level field `{key}`")
    for journey in plan["journeys"]:
        problems += check_journey(journey, names)
    ids = Counter(journey.get("id") for journey in plan["journeys"] if isinstance(journey, dict))
    problems += [f"{name}: the id is used {count} times" for name, count in ids.items() if count > 1]

    used = Counter()
    for journey in plan["journeys"]:
        if isinstance(journey, dict) and is_text_list(journey.get("sources", [])):
            used.update(journey["sources"])
    for entry in plan.get("not_testable", []):
        if not isinstance(entry, dict) or set(entry) != {"id", "reason"} or \
                not all(isinstance(entry[key], str) and entry[key].strip() for key in entry):
            problems.append(f"not_testable: {entry!r} is not {{id, reason}}")
        else:
            used[entry["id"]] += 1
    problems += [f"{source}: named {count} times in the plan" for source, count in used.items() if count > 1]

    if names is not None:
        named = {}
        for journey in plan["journeys"]:
            if isinstance(journey, dict):
                for field in ("automated_by", "exercised_by"):
                    checks = journey.get(field, {})
                    if isinstance(checks, dict):
                        for found in checks.values():
                            named.setdefault(journey.get("id"), set()).update(found if isinstance(found, list) else [])
        for check, journey in names.journey_steps():
            if journey not in ids:
                problems.append(f"{check}: names the journey {journey}, which the plan does not have")
            elif check not in named.get(journey, ()):
                problems.append(f"{check}: not listed in `automated_by` or `exercised_by` of {journey}")

    return problems


def check_catalogue(plan: dict, path: Path) -> list[str]:
    """Problems against the catalogue: every report used once, declined ones marked, dates counted."""
    reports = {}
    with path.open(encoding="utf-8") as lines:
        for line in lines:
            if line.strip():
                report = json.loads(line)
                reports[report["id"]] = report
    problems = []
    used = Counter()
    for journey in plan["journeys"]:
        sources = journey.get("sources", [])
        used.update(sources)
        known = [reports[source] for source in sources if source in reports]
        dates = {ref["date"] for report in known for ref in report.get("refs", []) if ref.get("date")}
        dates |= {report["date"] for report in known if report.get("date")}
        if known and journey.get("reported_dates") != len(dates):
            problems.append(f"{journey.get('id')}: reported_dates is {journey.get('reported_dates')}, "
                            f"the catalogue has {len(dates)} dates")
        declined = [report["id"] for report in known if report.get("status") == "declined"]
        if declined and (journey.get("note") != DECLINED_NOTE or len(declined) != len(known)):
            problems.append(f"{journey.get('id')}: {', '.join(declined)} was declined; keep declined reports in a "
                            f"journey of their own with the note {DECLINED_NOTE!r}")
        if not declined and journey.get("note") == DECLINED_NOTE:
            problems.append(f"{journey.get('id')}: marked declined, but no source was declined")
    for entry in plan.get("not_testable", []):
        if isinstance(entry, dict) and "id" in entry:
            used[entry["id"]] += 1
    problems += [f"{source}: not in the catalogue" for source in used if source not in reports]
    missing = [source for source in reports if source not in used]
    if missing:
        problems.append(f"{len(missing)} catalogue ids are in no journey: {', '.join(missing[:40])}"
                        + (" …" if len(missing) > 40 else ""))
    return problems


def table(rows: list[list[str]]) -> str:
    widths = [max(len(row[column]) for row in rows) for column in range(len(rows[0]))]
    return "\n".join("  ".join(cell.ljust(width) for cell, width in zip(row, widths)).rstrip() for row in rows)


def cell(counts: Counter) -> str:
    """`covered/partly/uncovered` for one area on one platform; `-` when no journey applies."""
    return "/".join(str(counts[state]) for state in STATUSES) if counts else "-"


def report(plan: dict) -> str:
    journeys = plan["journeys"]
    lines = []
    by_priority = Counter(journey["priority"] for journey in journeys)
    sources = sum(len(journey["sources"]) for journey in journeys)
    lines.append(f"{len(journeys)} journeys ({', '.join(f'{by_priority[p]} {p}' for p in PRIORITIES)}), "
                 f"{sources} reports in them, {len(plan.get('not_testable', []))} not testable, "
                 f"{sum(1 for journey in journeys if journey['reported_dates'] > 1)} reported on more than one date")

    lines.append("\nStatus by platform (journeys):")
    rows = [["platform", "journeys", *STATUSES, "p0", "p0 covered", "p0 partly", "p0 uncovered"]]
    for platform in PLATFORMS:
        mine = [journey for journey in journeys if platform in journey["platforms"]]
        states = Counter(journey["status"][platform] for journey in mine)
        first = Counter(journey["status"][platform] for journey in mine if journey["priority"] == "p0")
        rows.append([platform, str(len(mine)), *(str(states[state]) for state in STATUSES),
                     str(sum(first.values())), *(str(first[state]) for state in STATUSES)])
    lines.append(table(rows))

    lines.append("\nCoverage by area and platform (covered/partly/uncovered):")
    rows = [["area", "journeys", *PLATFORMS]]
    for area in AREAS:
        mine = [journey for journey in journeys if journey["area"] == area]
        if mine:
            rows.append([area, str(len(mine)), *(
                cell(Counter(journey["status"][platform] for journey in mine if platform in journey["platforms"]))
                for platform in PLATFORMS)])
    lines.append(table(rows))

    lines.append("\nNeeds (journeys):")
    needs = Counter(need for journey in journeys for need in journey["needs"])
    lines.append("  " + ", ".join(f"{need} {needs[need]}" for need in NEEDS))

    lines.append("\np0 journeys (c covered, p partly, u uncovered):")
    rows = [["id", "status", "needs", "title"]]
    for journey in journeys:
        if journey["priority"] == "p0":
            states = " ".join(f"{platform}:{journey['status'][platform][0]}" for platform in journey["platforms"])
            rows.append([journey["id"], states, ",".join(journey["needs"]) or "-", journey["title"]])
    lines.append(table(rows))
    return "\n".join(lines)


def markdown(plan: dict) -> str:
    """The two tables of docs/regression-journeys.md."""
    journeys = plan["journeys"]
    short = {"macos-gpui": "Mac", "windows": "Windows", "linux": "Linux",
             "ios": "iOS", "ipados": "iPadOS", "android": "Android", "web": "web"}
    lines = ["| Area | Journeys | " + " | ".join(short[platform] for platform in PLATFORMS) + " |",
             "| --- | --- | " + " | ".join("---" for _ in PLATFORMS) + " |"]
    for area in (*AREAS, None):
        mine = [journey for journey in journeys if area is None or journey["area"] == area]
        if mine:
            cells = [cell(Counter(journey["status"][platform] for journey in mine if platform in journey["platforms"]))
                     for platform in PLATFORMS]
            cells = ["" if text == "-" else text for text in cells]
            name = "**all**" if area is None else f"`{area}`"
            lines.append(f"| {name} | {len(mine)} | " + " | ".join(cells) + " |")
    lines.append("")
    letters = {"covered": "c", "partly": "p", "uncovered": "**u**"}
    lines.append("| Journey | Behaviour | Needs | " + " | ".join(short[platform] for platform in PLATFORMS) + " |")
    lines.append("| --- | --- | --- | " + " | ".join("---" for _ in PLATFORMS) + " |")
    for journey in journeys:
        if journey["priority"] == "p0":
            states = [letters[journey["status"][platform]] if platform in journey["platforms"] else ""
                      for platform in PLATFORMS]
            title = journey["title"].replace("|", "\\|")
            lines.append(f"| `{journey['id']}` | {title} | {', '.join(journey['needs'])} | " + " | ".join(states) + " |")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("catalogue", nargs="?", type=Path, help="the catalogue of reports (JSON lines)")
    parser.add_argument("--plan", type=Path, default=HERE / "journeys.json")
    parser.add_argument("--no-checks", action="store_true", help="do not look check names up in the repository")
    parser.add_argument("--quiet", action="store_true", help="print problems only")
    parser.add_argument("--markdown", action="store_true", help="print the tables of docs/regression-journeys.md")
    arguments = parser.parse_args()

    try:
        plan = json.loads(arguments.plan.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        print(f"{arguments.plan}: {error}", file=sys.stderr)
        return 1
    problems = check_plan(plan, None if arguments.no_checks else CheckNames(ROOT))
    if not problems and arguments.catalogue:
        problems = check_catalogue(plan, arguments.catalogue)
    for problem in problems:
        print(problem, file=sys.stderr)
    if problems:
        print(f"\n{len(problems)} problems in {arguments.plan}", file=sys.stderr)
        return 1
    if arguments.markdown:
        print(markdown(plan))
    elif not arguments.quiet:
        print(report(plan))
        if not arguments.catalogue:
            print("\nNo catalogue given: source ids were checked for duplicates only.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
