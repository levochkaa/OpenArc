#!/usr/bin/env -S python3 -I
"""Starts one agent thread a week for the new releases of Ladybird, pi and GPUI.

Runs on the Mac; see docs/weekly-updates.md.

  tick      what the LaunchAgent runs every 30 minutes: does nothing until the
            night from Friday to Saturday (from 01:00 on Saturday, this Mac's
            time), then looks once for what is newer than main and starts one
            thread for all of it; a night the Mac was off is made up for later
            on Saturday
  check     the same now, whatever the day; --only picks updates, --dry-run
            prints what would start
  status    the last run, and each update's own status

What is new, what each update asks of the agent and its state are in
script/ladybird_watch.py, script/pi_watch.py and script/gpui_watch.py; each has
its own `done` and `retry`. Standard library only; run with python3 -I.
"""

from __future__ import annotations

import argparse
import datetime as dt
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gpui_watch  # noqa: E402
import ladybird_watch  # noqa: E402
import pi_watch  # noqa: E402

common = pi_watch.common

# In the order the thread does them. The first two ship in one Beta; GPUI waits for the owner's OK on its own branch.
UPDATES = {"ladybird": ladybird_watch, "pi": pi_watch, "gpui": gpui_watch}
BETA = ("ladybird", "pi")
SATURDAY = 5
START_HOUR = 1
# Until this hour a failed look (offline, a release still uploading) waits for the next tick; then the rest starts without it.
PATIENT_UNTIL_HOUR = 4
# OSError covers urllib's errors, ValueError a reply that is not JSON.
FAILURES = (RuntimeError, OSError, ValueError, subprocess.TimeoutExpired)


def state_file() -> Path:
    return common.state_dir() / "weekly-update.json"


def load_state() -> dict:
    return common.read_json(state_file(), {})


def save_state(state: dict) -> None:
    common.write_json(state_file(), state)


def local_now() -> dt.datetime:
    return dt.datetime.now()


def due_night(now: dt.datetime) -> str | None:
    """The Saturday whose run is due at `now`, or None on any other day and before its hour."""
    return now.date().isoformat() if now.weekday() == SATURDAY and now.hour >= START_HOUR else None


BETA_STEPS = """\
{names}: one Beta. Do the engine-update skill's step 1 {each}, in commits of its own on this branch. Then do
the skill's steps 2 to 7 once: build, test, every smoke test, one version bump, one Beta with one set of release notes,
{handover}, one message to the owner. Never promote the Beta to the stable channel without the owner's OK."""
LEAVE_OUT = """\
An update that cannot be finished does not hold up the others: take its commits out, run its `done --result abandoned
--note "<why>"` and say so in the message."""
GPUI_STEPS = "GPUI: {when} on its own branch, as its section says. It ends with a report, not a release."


def make_prompt(briefs: dict[str, str]) -> str:
    beta = [name for name in BETA if name in briefs]
    steps = []
    if beta:
        several = len(beta) > 1
        steps.append(BETA_STEPS.format(
            names=" and ".join({"ladybird": "Ladybird", "pi": "pi"}[name] for name in beta),
            each="for each in turn" if several else "for it",
            handover="each one's handover and `done`" if several else "its handover and `done`",
        ))
    if "gpui" in briefs:
        steps.append(GPUI_STEPS.format(when="after that Beta is out," if beta else "work"))
    if len(briefs) > 1:
        steps.append(LEAVE_OUT)
    return "\n\n".join([
        "OpenArc's weekly update. New since the last one:",
        *(f"## {text.strip()}" for text in briefs.values()),
        "## How to do it",
        "You own this from start to finish, in this thread, one update after the other. The skills are\n"
        ".claude/skills/engine-update/SKILL.md (Ladybird, pi) and .claude/skills/gpui-update/SKILL.md (GPUI). Where a\n"
        "skill speaks of a thread and a branch for one update, this thread is that of all of them.",
        *steps,
        "Message the owner on Telegram only when the Beta is out, when GPUI is ready for the owner's OK, or when you are\n"
        "blocked.",
    ]) + "\n"


def free_branch(checkout: Path, day: str) -> str:
    """tech/weekly-<day>, numbered when a run by hand already took it."""
    name = f"tech/weekly-{day}"
    listed = common.run(["git", "-C", str(checkout), "branch", "--list", "--format=%(refname:short)", f"{name}*"])
    taken = listed.stdout.decode().split()
    number = 1
    while (branch := name if number == 1 else f"{name}-{number}") in taken:
        number += 1
    return branch


def start(names: list[str], *, force: bool, dry_run: bool, patient: bool) -> tuple[int, bool]:
    """Looks for the named updates and starts one thread for the new ones. Returns the exit code and whether the
    week's run is over (False: the next tick tries again)."""
    checkout = common.primary_checkout()
    found, briefs, failed = {}, {}, []
    for name in names:
        module = UPDATES[name]
        try:
            if update := module.look(checkout, force=force, dry_run=dry_run):
                found[name] = update
        except FAILURES as error:
            common.log(f"{name}: looking for a release failed: {str(error)[:300]}")
            failed.append(name)
    if failed and patient:
        common.log("trying again on the next tick")
        return 0, False
    for name, update in found.items():
        try:
            briefs[name] = UPDATES[name].brief(checkout, update, dry_run=dry_run)
        except FAILURES as error:
            common.log(f"{name}: preparing the update failed: {str(error)[:500]}")
            failed.append(name)
    if failed and patient:
        common.log("trying again on the next tick")
        return 0, False
    if not briefs:
        common.log("nothing to start")
        return (1, False) if failed else (0, True)

    labels = ", ".join(found[name]["label"] for name in briefs)
    state = load_state()
    try:
        thread = common.start_agent_thread(
            checkout, title=f"Weekly update: {labels}", branch=free_branch(checkout, local_now().date().isoformat()),
            prompt=make_prompt(briefs), dry_run=dry_run,
        )
    except FAILURES as error:
        failures = state.get("thread_failures", 0) + 1
        state["thread_failures"] = failures
        save_state(state)
        common.log(f"t3 thread start failed ({failures}): {str(error)[:500]}")
        if failures == 3:
            common.notify(f"OpenArc: the weekly update ({labels}) failed to start its agent thread 3 times: "
                          f"{str(error)[:300]}")
        return 1, False
    if dry_run:
        return 0, False
    for name in briefs:
        UPDATES[name].begin(found[name], thread)
    link = thread.get("link") or thread.get("threadId") or thread.get("output", "")
    state.update(thread_failures=0, last={"started_at": common.now(), "updates": labels, "failed": failed, "thread": thread})
    save_state(state)
    changes = "; ".join(f"{found[name]['label']} (from {found[name]['from']})" for name in briefs)
    left_out = f" Left out, its check or preparation failed: {', '.join(failed)}." if failed else ""
    common.notify(f"OpenArc: started the weekly update: {changes}.{left_out} Agent thread: {link}")
    common.log(f"started agent thread for {labels}: {link}")
    return 0, True


def cmd_tick(args) -> int:
    now = local_now()
    night = due_night(now)
    if not night or load_state().get("night") == night:
        return 0
    with common.locked("weekly-tick") as ok:
        if not ok:
            return 0
        code, over = start(list(UPDATES), force=False, dry_run=False, patient=now.hour < PATIENT_UNTIL_HOUR)
        if over:
            save_state({**load_state(), "night": night})
        return code


def cmd_check(args) -> int:
    with common.locked("weekly-tick") as ok:
        if not ok:
            return 1
        names = [name for name in UPDATES if not args.only or name in args.only]
        return start(names, force=args.force, dry_run=args.dry_run, patient=False)[0]


def cmd_status(args) -> int:
    state = load_state()
    last = state.get("last")
    print(f"last weekly run  {state.get('night')}")
    if last:
        print(f"last thread      {last['started_at']}  {last['updates']}")
        print(f"                 {last['thread'].get('link') or last['thread'].get('threadId')}")
    for name, module in UPDATES.items():
        print(f"\n== {name}")
        module.cmd_status(argparse.Namespace(json=False))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("tick", help="what the LaunchAgent runs").set_defaults(func=cmd_tick)
    p = sub.add_parser("check", help="look now and start the thread")
    p.add_argument("--only", action="append", choices=tuple(UPDATES), help="only this update; may be repeated")
    p.add_argument("--dry-run", action="store_true", help="print what would start; change nothing")
    p.add_argument("--force", action="store_true", help="start a release that was already attempted")
    p.set_defaults(func=cmd_check)
    sub.add_parser("status", help="the last run and each update's status").set_defaults(func=cmd_status)
    args = parser.parse_args()
    return args.func(args) or 0


if __name__ == "__main__":
    sys.exit(main())
