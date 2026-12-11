#!/usr/bin/env -S python3 -I
"""Keeps OpenArc's Ladybird engine on Ladybird's newest release.

Runs on the Mac only, where Ladybird builds; see docs/ladybird-updates.md.

  tick      what the LaunchAgent runs: look for a Ladybird release newer than
            main's Ladybird/engine/LADYBIRD_COMMIT and start one agent thread
            for it (the engine-update skill), then hold newer releases until
            that update is done; at most one update starts per week
            (OPENARC_LADYBIRD_MIN_DAYS, default 7)
  check     the same, by hand; --dry-run prints what would start
  status    the current update and the last check (JSON with --json)
  done      the agent finished the update; lets the next one start
  retry     forget an attempt, so the next tick starts it again in a new thread
  notify    send a Telegram message (KODYA_BOT_TOKEN, KODYA_CHAT_ID)

Shares notify, locks and the thread start with script/chromium_host/chromium_watch.py.
Standard library only; run with python3 -I.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "chromium_host"))
import chromium_watch as common  # noqa: E402 - shares notify, locks, state and the thread start

LADYBIRD_GIT_URL = "https://github.com/LadybirdBrowser/ladybird.git"
RELEASE_URL = "https://github.com/LadybirdBrowser/ladybird/releases/tag/{tag}"
COMMIT_FILE = "Ladybird/engine/LADYBIRD_COMMIT"
# Ladybird's releases are tagged <year>.<week>.<n>, for example 2026.48.1.
RELEASE_TAG = re.compile(r"^\d{4}\.\d+\.\d+$")
# Ladybird tags several releases a week; each update ends in a Beta, so one starts at most this often.
MIN_DAYS = float(os.environ.get("OPENARC_LADYBIRD_MIN_DAYS", "7"))


def state_file() -> Path:
    return common.state_dir() / "ladybird-update.json"


def load_state() -> dict:
    return common.read_json(state_file(), {})


def save_state(state: dict) -> None:
    common.write_json(state_file(), state)


def release_tags() -> dict[str, str]:
    """Every release tag and the commit it points at (annotated tags peeled)."""
    out = common.run(["git", "ls-remote", "--tags", LADYBIRD_GIT_URL], timeout=60).stdout.decode()
    tags: dict[str, str] = {}
    for line in out.splitlines():
        commit, ref = line.split("\t", 1)
        name = ref.removeprefix("refs/tags/")
        peeled = name.endswith("^{}")
        name = name.removesuffix("^{}")
        if not RELEASE_TAG.match(name):
            continue
        if peeled or name not in tags:
            tags[name] = commit
    return tags


def baseline(checkout: Path, tags: dict[str, str]) -> dict:
    """The Ladybird commit main ships, and its release tag when it is one."""
    commit = common.run(["git", "-C", str(checkout), "show", f"main:{COMMIT_FILE}"]).stdout.decode().strip()
    return {"commit": commit, "tag": next((tag for tag, c in tags.items() if c == commit), None)}


def build_root_source() -> Path:
    return Path(os.environ.get("OPENARC_LADYBIRD_ROOT") or common.HOME / "ladybird-engine") / "ladybird"


def is_ancestor(commit: str, of: str) -> bool | None:
    """Whether `commit` is in the history of `of`, from the build root's clone; None when it cannot tell."""
    source = build_root_source()
    if not (source / ".git").exists():
        return None
    result = common.run(["git", "-C", str(source), "merge-base", "--is-ancestor", commit, of], check=False)
    return {0: True, 1: False}.get(result.returncode)


def pick_target(tags: dict[str, str], base: dict) -> dict | None:
    if not tags:
        return None
    newest = max(tags, key=common.version_tuple)
    target = {"tag": newest, "commit": tags[newest]}
    if target["commit"] == base["commit"]:
        return None
    if base["tag"]:
        return target if common.version_tuple(newest) > common.version_tuple(base["tag"]) else None
    # main pins a commit between releases: newer unless the release is already in its history.
    return None if is_ancestor(target["commit"], base["commit"]) else target


THREAD_PROMPT = """\
OpenArc's Ladybird engine has a new release to move to.

- Update: Ladybird {base} -> {tag} (commit {commit})
- Release notes: {release_url}

You own this update from start to finish. Follow the engine-update skill
(.claude/skills/engine-update/SKILL.md) and its Ladybird part
(.claude/skills/engine-update/ladybird.md): move Ladybird/engine/LADYBIRD_COMMIT
to the release, build it on this Mac with script/ladybird_engine.sh, port
OpenArc's layer (Ladybird/engine/openarc, appkit, patches) to every API change,
then build the app, test, smoke test on Ladybird, publish a Beta release and
message the owner. Message the owner on Telegram only when the Beta is out or
when you are blocked. Never promote it to the stable channel without the
owner's OK. When done, run `script/ladybird_watch.py done --result released`.
"""


def describe(base: dict) -> str:
    return base["tag"] or f"commit {base['commit'][:10]}"


def cmd_check(args) -> int:
    with common.locked("ladybird-tick") as ok:
        if not ok:
            return 0
        checkout = common.primary_checkout()
        state = load_state()
        try:
            tags = release_tags()
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            # Offline: try again on the next tick.
            common.log(f"release check failed: {str(error)[:300]}")
            return 0
        base = baseline(checkout, tags)
        target = pick_target(tags, base)
        if not args.dry_run:
            state["last_check"] = common.now()
            state["newest"] = max(tags, key=common.version_tuple) if tags else None
            save_state(state)
        if not target:
            common.log(f"up to date: main ships {describe(base)}")
            return 0
        current = state.get("current") or {}
        if current.get("hold") and current.get("tag") != target["tag"]:
            common.log(f"{target['tag']} is newer, but {current.get('tag')} waits for its agent (hold)")
            return 0
        attempts = state.setdefault("attempts", {})
        if target["tag"] in attempts and not args.force:
            common.log(f"{target['tag']} was already attempted ({attempts[target['tag']].get('result')}); `retry` starts it again")
            return 0
        # A retry of the same release starts at once; a newer one waits a week after the last start.
        if current.get("started_at") and current.get("tag") != target["tag"] and not args.force:
            next_start = dt.datetime.fromisoformat(current["started_at"]) + dt.timedelta(days=MIN_DAYS)
            if dt.datetime.now(dt.timezone.utc) < next_start:
                common.log(f"{target['tag']} is newer; the next update starts after {next_start.isoformat(timespec='minutes')}")
                return 0
        prompt = THREAD_PROMPT.format(
            base=describe(base), tag=target["tag"], commit=target["commit"],
            release_url=RELEASE_URL.format(tag=target["tag"]),
        )
        try:
            info = common.start_agent_thread(
                checkout,
                title=f"Ladybird {target['tag']} update",
                branch=f"tech/ladybird-{target['tag']}",
                prompt=prompt,
                dry_run=args.dry_run,
            )
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            failures = state.get("thread_failures", 0) + 1
            state["thread_failures"] = failures
            save_state(state)
            common.log(f"t3 thread start failed ({failures}): {str(error)[:500]}")
            if failures == 3:
                common.notify(
                    f"OpenArc: Ladybird {target['tag']} is out, but its agent thread failed to start 3 times: "
                    f"{str(error)[:300]}"
                )
            return 1
        if args.dry_run:
            return 0
        link = info.get("link") or info.get("threadId") or info.get("output", "")
        state["current"] = {
            "tag": target["tag"], "commit": target["commit"], "base": base,
            "result": "open", "hold": True, "started_at": common.now(), "thread": info,
        }
        attempts[target["tag"]] = {"started_at": common.now(), "result": "open"}
        state["thread_failures"] = 0
        save_state(state)
        common.notify(f"OpenArc: started the update to Ladybird {target['tag']} from {describe(base)}. Agent thread: {link}")
        common.log(f"started agent thread for Ladybird {target['tag']}: {link}")
        return 0


def cmd_status(args) -> int:
    state = load_state()
    if args.json:
        print(json.dumps(state, indent=2, sort_keys=True))
        return 0
    current = state.get("current")
    print(f"last check  {state.get('last_check')}  newest release {state.get('newest')}")
    if not current:
        print("no update yet")
        return 0
    thread = current.get("thread") or {}
    print(f"update      {describe(current['base'])} -> {current['tag']} ({current['commit'][:10]})")
    print(f"result      {current.get('result')}  hold {current.get('hold')}")
    print(f"thread      {thread.get('link') or thread.get('threadId')}")
    if current.get("note"):
        print(f"note        {current['note']}")
    return 0


def cmd_done(args) -> int:
    with common.locked("ladybird-tick", wait=True):
        state = load_state()
        current = state.get("current")
        if not current:
            raise SystemExit("error: no update in progress")
        current.update(result=args.result, hold=False, closed_at=common.now())
        if args.note:
            current["note"] = args.note
        state.setdefault("attempts", {}).setdefault(current["tag"], {}).update(result=args.result, finished_at=common.now())
        save_state(state)
    print(f"Ladybird {current['tag']}: {args.result}; the next tick may start a newer update")
    return 0


def cmd_retry(args) -> int:
    with common.locked("ladybird-tick", wait=True):
        state = load_state()
        current = state.get("current") or {}
        tag = args.tag or current.get("tag")
        if not tag:
            raise SystemExit("error: no update to retry")
        state.get("attempts", {}).pop(tag, None)
        if current.get("tag") == tag:
            current["hold"] = False
        save_state(state)
    print(f"forgot Ladybird {tag}; the next tick starts it again in a new thread")
    return 0


def cmd_notify(args) -> int:
    text = " ".join(args.text)
    if args.test:
        text = f"[TEST] {text or 'OpenArc automation test message; nothing to do.'}"
    return 0 if common.notify(text) else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    for name in ("tick", "check"):
        p = sub.add_parser(name, help="look for a newer Ladybird release and start its agent thread")
        p.add_argument("--dry-run", action="store_true", help="print what would start; change nothing")
        p.add_argument("--force", action="store_true", help="start even if this release was attempted or the week is not over")
        p.set_defaults(func=cmd_check)

    p = sub.add_parser("status")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_status)

    p = sub.add_parser("done", help="the agent finished; release the hold")
    p.add_argument("--result", choices=("released", "abandoned", "failed"), required=True)
    p.add_argument("--note")
    p.set_defaults(func=cmd_done)

    p = sub.add_parser("retry", help="forget an attempt so the next tick starts it again")
    p.add_argument("--tag")
    p.set_defaults(func=cmd_retry)

    p = sub.add_parser("notify", help="send a Telegram message")
    p.add_argument("--test", action="store_true", help="label the message as a test")
    p.add_argument("text", nargs="*")
    p.set_defaults(func=cmd_notify)

    args = parser.parse_args()
    return args.func(args) or 0


if __name__ == "__main__":
    sys.exit(main())
