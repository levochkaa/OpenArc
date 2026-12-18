#!/usr/bin/env -S python3 -I
"""Keeps OpenArc's vendored GPUI on the GPUI of Zed's newest stable release.

Runs on the Mac only; see docs/gpui-updates.md.

  tick      what the LaunchAgent runs: read the GPUI commit Zed's newest stable
            release builds with (the `rev` of `gpui` in its Cargo.toml); when it
            is ahead of main's ThirdParty/gpui/GPUI_COMMIT, check which of
            OpenArc's patches still apply, vendor it without them in a commit
            of its own, and start one agent thread from that commit (the
            gpui-update skill); newer releases wait until that update is done
            and at least a week after it started (OPENARC_GPUI_MIN_DAYS)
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
import shutil
import subprocess
import sys
import urllib.error
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "chromium_host"))
import chromium_watch as common  # noqa: E402 - shares notify, locks, state and the thread start

ZED_GIT_URL = "https://github.com/zed-industries/zed.git"
ZED_MANIFEST_URL = "https://raw.githubusercontent.com/zed-industries/zed/{tag}/Cargo.toml"
ZED_RELEASE_URL = "https://github.com/zed-industries/zed/releases/tag/{tag}"
GPUI_REPOSITORY = "zed-industries/gpui"
GPUI_COMPARE_API = "https://api.github.com/repos/" + GPUI_REPOSITORY + "/compare/{base}...{head}"
GPUI_COMPARE_URL = "https://github.com/" + GPUI_REPOSITORY + "/compare/{base}...{head}"
COMMIT_FILE = "ThirdParty/gpui/GPUI_COMMIT"
# Zed's stable releases are tagged v<major>.<minor>.<patch>; previews end in -pre.
STABLE_TAG = re.compile(r"^v\d+\.\d+\.\d+$")
# The `gpui` line of Zed's root Cargo.toml: gpui = { git = ".../zed-industries/gpui", rev = "<commit>", ... }
GPUI_PIN = re.compile(
    r'^gpui\s*=\s*\{[^}\n]*git\s*=\s*"https://github\.com/zed-industries/gpui(?:\.git)?"[^}\n]*rev\s*=\s*"([0-9a-f]{40})"',
    re.MULTILINE,
)
# Zed ships a stable release every week; each update is a port of every patch, so one starts at most this often.
MIN_DAYS = float(os.environ.get("OPENARC_GPUI_MIN_DAYS", "7"))
# Vendoring fetches GPUI and its dependencies; a first fetch takes minutes.
VENDOR_TIMEOUT = 1800


def state_file() -> Path:
    return common.state_dir() / "gpui-update.json"


def load_state() -> dict:
    return common.read_json(state_file(), {})


def save_state(state: dict) -> None:
    common.write_json(state_file(), state)


def newest_stable_tag() -> str | None:
    out = common.run(["git", "ls-remote", "--tags", "--refs", ZED_GIT_URL, "v*"], timeout=120).stdout.decode()
    tags = [line.split("\t", 1)[1].removeprefix("refs/tags/") for line in out.splitlines() if "\t" in line]
    stable = [tag for tag in tags if STABLE_TAG.match(tag)]
    return max(stable, key=common.version_tuple) if stable else None


def gpui_pin(tag: str) -> str | None:
    """The GPUI commit a Zed release builds with; None for a release that still carried GPUI in its own tree."""
    with common.http_get(ZED_MANIFEST_URL.format(tag=tag)) as response:
        manifest = response.read().decode()
    match = GPUI_PIN.search(manifest)
    return match.group(1) if match else None


def baseline(checkout: Path) -> str:
    return common.run(["git", "-C", str(checkout), "show", f"{common.MAIN_REF}:{COMMIT_FILE}"]).stdout.decode().strip()


def relation(base: str, head: str) -> dict:
    """How `head` stands to `base` in GPUI's history, as GitHub compares them: status is ahead, behind, identical
    or diverged."""
    headers = {"Accept": "application/vnd.github+json"}
    if token := os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN"):
        headers["Authorization"] = f"Bearer {token}"
    with common.http_get(GPUI_COMPARE_API.format(base=base, head=head) + "?per_page=1", headers) as response:
        compared = json.load(response)
    return {"status": compared.get("status"), "ahead_by": compared.get("ahead_by"), "behind_by": compared.get("behind_by")}


def pick_target(base: str) -> tuple[dict | None, str]:
    """The update to start, if any, and a line saying why or why not."""
    tag = newest_stable_tag()
    if not tag:
        return None, "Zed has no stable release tag"
    commit = gpui_pin(tag)
    if not commit:
        return None, f"Zed {tag} names no GPUI commit"
    if commit == base:
        return None, f"up to date: main vendors the GPUI of Zed {tag} ({commit[:10]})"
    compared = relation(base, commit)
    # main may be ahead of the stable release: an update by hand to a preview's or main's GPUI.
    if compared["status"] not in ("ahead", "diverged"):
        return None, f"up to date: main's GPUI {base[:10]} is not older than Zed {tag}'s {commit[:10]} ({compared['status']})"
    return {"tag": tag, "commit": commit, "commits": compared["ahead_by"]}, f"Zed {tag} builds with GPUI {commit[:10]}, {compared['ahead_by']} commits ahead of main's {base[:10]}"


def prepare(checkout: Path, target: dict, dry_run: bool) -> dict:
    """What is cheap, before the thread starts: the patch report, and the new GPUI without OpenArc's patches as a
    commit on main for the thread's branch to start from. Returns {"report": text, "commit": sha}."""
    worktree = common.state_dir() / "gpui-prepare"
    git = ["git", "-C", str(checkout)]
    env = {**os.environ, "GPUI_REV": target["commit"]}
    if dry_run:
        common.log(f"dry run: would vendor GPUI {target['commit']} in {worktree} and commit it for the thread")
        return {"report": "(dry run: the patches were not checked)", "commit": common.MAIN_REF}
    common.run([*git, "worktree", "remove", "--force", str(worktree)], check=False)
    shutil.rmtree(worktree, ignore_errors=True)
    common.run([*git, "worktree", "prune"], check=False)
    common.run([*git, "worktree", "add", "--detach", str(worktree), common.MAIN_REF], timeout=300)
    try:
        vendor = str(worktree / "script/gpui_vendor.sh")
        # The report first: it leaves the tree alone. A patch that fails is the agent's to port.
        checked = common.run([vendor, "--check"], cwd=worktree, env=env, check=False, timeout=VENDOR_TIMEOUT)
        report = checked.stdout.decode(errors="replace").strip()
        if not report:
            raise RuntimeError(f"gpui_vendor.sh --check printed no report: {checked.stderr.decode(errors='replace')[-1000:]}")
        common.run([vendor, "--pristine"], cwd=worktree, env=env, timeout=VENDOR_TIMEOUT)
        inside = ["git", "-C", str(worktree)]
        common.run([*inside, "add", "-A", "ThirdParty/gpui"])
        common.run([
            *inside, "commit", "--quiet", "-m",
            f"tech(gpui): vendor gpui {target['commit'][:10]} without openarc's patches\n\n"
            f"The GPUI of Zed {target['tag']}, as script/gpui_vendor.sh --pristine writes it. The patches in\n"
            "ThirdParty/gpui/patches are not applied yet: the update's next commits port them.",
        ])
        commit = common.run([*inside, "rev-parse", "HEAD"]).stdout.decode().strip()
        # A ref of its own keeps the commit until the thread's branch holds it.
        common.run([*git, "update-ref", f"refs/openarc/gpui-update/{target['tag']}", commit])
    finally:
        common.run([*git, "worktree", "remove", "--force", str(worktree)], check=False)
    return {"report": report, "commit": commit}


THREAD_PROMPT = """\
OpenArc's vendored GPUI has a newer GPUI to move to: the one Zed's newest stable release builds with.

- Update: GPUI {base} -> {commit} ({commits} commits), the GPUI of Zed {tag}
- Zed's release: {release_url}
- GPUI's changes: {compare_url}

This branch starts from a commit that already vendors the new GPUI without OpenArc's patches
(`script/gpui_vendor.sh --pristine`), so ThirdParty/gpui does not build yet. The patches were checked
against it in order (`script/gpui_vendor.sh --check`):

{report}

You own this update from start to finish. Follow the gpui-update skill
(.claude/skills/gpui-update/SKILL.md): port the patches with `script/gpui_port.py`, port the shell
(Desktop/) to GPUI's API changes, update Desktop/Cargo.lock and the credits, build and test for the
Mac, check that the Windows and Linux targets compile, run the live checks on all three systems, and
report to the owner with what was ported and what to look at. Do not land it on main or publish a
release without the owner's OK. Message the owner on Telegram only when the update is ready for that
OK or when you are blocked. When it is ready, run `script/gpui_watch.py done --result ready`.
"""


def cmd_check(args) -> int:
    with common.locked("gpui-tick") as ok:
        if not ok:
            return 0
        checkout = common.primary_checkout()
        state = load_state()
        try:
            base = baseline(checkout)
            target, why = pick_target(base)
        except (RuntimeError, subprocess.TimeoutExpired, urllib.error.URLError, OSError, ValueError) as error:
            # Offline, or GitHub's hourly limit for requests without a token: try again on the next tick.
            common.log(f"release check failed: {str(error)[:300]}")
            return 0
        if not args.dry_run:
            state["last_check"] = common.now()
            state["last_result"] = why
            save_state(state)
        common.log(why)
        if not target:
            return 0
        current = state.get("current") or {}
        if current.get("hold") and current.get("commit") != target["commit"]:
            common.log(f"Zed {target['tag']} is newer, but the update to Zed {current.get('tag')}'s GPUI waits for its agent (hold)")
            return 0
        attempts = state.setdefault("attempts", {})
        if target["commit"] in attempts and not args.force:
            common.log(f"GPUI {target['commit'][:10]} was already attempted ({attempts[target['commit']].get('result')}); `retry` starts it again")
            return 0
        # A retry of the same commit starts at once; a newer one waits a week after the last start.
        if current.get("started_at") and current.get("commit") != target["commit"] and not args.force:
            next_start = dt.datetime.fromisoformat(current["started_at"]) + dt.timedelta(days=MIN_DAYS)
            if dt.datetime.now(dt.timezone.utc) < next_start:
                common.log(f"Zed {target['tag']} is newer; the next update starts after {next_start.isoformat(timespec='minutes')}")
                return 0
        try:
            prepared = prepare(checkout, target, args.dry_run)
            prompt = THREAD_PROMPT.format(
                base=base[:10], commit=target["commit"], commits=target["commits"], tag=target["tag"],
                release_url=ZED_RELEASE_URL.format(tag=target["tag"]),
                compare_url=GPUI_COMPARE_URL.format(base=base[:10], head=target["commit"][:10]),
                report=prepared["report"],
            )
            info = common.start_agent_thread(
                checkout,
                title=f"GPUI update to Zed {target['tag']}",
                branch=f"tech/gpui-zed-{target['tag']}",
                prompt=prompt,
                dry_run=args.dry_run,
                base=prepared["commit"],
            )
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            failures = state.get("thread_failures", 0) + 1
            state["thread_failures"] = failures
            save_state(state)
            common.log(f"preparing the update or starting its thread failed ({failures}): {str(error)[:500]}")
            if failures == 3:
                common.notify(
                    f"OpenArc: Zed {target['tag']} has a newer GPUI, but its update failed to start 3 times: "
                    f"{str(error)[:300]}"
                )
            return 1
        if args.dry_run:
            return 0
        link = info.get("link") or info.get("threadId") or info.get("output", "")
        state["current"] = {
            "tag": target["tag"], "commit": target["commit"], "base": base, "vendored": prepared["commit"],
            "report": prepared["report"], "result": "open", "hold": True, "started_at": common.now(), "thread": info,
        }
        attempts[target["commit"]] = {"tag": target["tag"], "started_at": common.now(), "result": "open"}
        state["thread_failures"] = 0
        save_state(state)
        common.notify(
            f"OpenArc: started the GPUI update to Zed {target['tag']}'s ({target['commit'][:10]}, "
            f"{target['commits']} commits). Agent thread: {link}"
        )
        common.log(f"started agent thread for GPUI {target['commit'][:10]}: {link}")
        return 0


def cmd_status(args) -> int:
    state = load_state()
    if args.json:
        print(json.dumps(state, indent=2, sort_keys=True))
        return 0
    current = state.get("current")
    print(f"last check  {state.get('last_check')}  {state.get('last_result')}")
    if not current:
        print("no update yet")
        return 0
    thread = current.get("thread") or {}
    print(f"update      GPUI {current['base'][:10]} -> {current['commit'][:10]} (Zed {current['tag']})")
    print(f"result      {current.get('result')}  hold {current.get('hold')}")
    print(f"thread      {thread.get('link') or thread.get('threadId')}")
    if current.get("note"):
        print(f"note        {current['note']}")
    if current.get("report"):
        print(f"patches\n{current['report']}")
    return 0


def cmd_done(args) -> int:
    with common.locked("gpui-tick", wait=True):
        state = load_state()
        current = state.get("current")
        if not current:
            raise SystemExit("error: no update in progress")
        current.update(result=args.result, hold=False, closed_at=common.now())
        if args.note:
            current["note"] = args.note
        state.setdefault("attempts", {}).setdefault(current["commit"], {}).update(result=args.result, finished_at=common.now())
        save_state(state)
        # The thread's branch holds the vendored commit now.
        checkout = common.primary_checkout()
        common.run(["git", "-C", str(checkout), "update-ref", "-d", f"refs/openarc/gpui-update/{current['tag']}"], check=False)
    print(f"GPUI {current['commit'][:10]} (Zed {current['tag']}): {args.result}; the next tick may start a newer update")
    return 0


def cmd_retry(args) -> int:
    with common.locked("gpui-tick", wait=True):
        state = load_state()
        current = state.get("current") or {}
        commit = args.commit or current.get("commit")
        if not commit:
            raise SystemExit("error: no update to retry")
        state.get("attempts", {}).pop(commit, None)
        if current.get("commit") == commit:
            current["hold"] = False
        save_state(state)
    print(f"forgot GPUI {commit[:10]}; the next tick starts it again in a new thread")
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
        p = sub.add_parser(name, help="look for a newer GPUI in Zed's stable release and start its agent thread")
        p.add_argument("--dry-run", action="store_true", help="print what would start; change nothing")
        p.add_argument("--force", action="store_true", help="start even if this commit was attempted or the week is not over")
        p.set_defaults(func=cmd_check)

    p = sub.add_parser("status")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_status)

    p = sub.add_parser("done", help="the agent finished; release the hold")
    p.add_argument("--result", choices=("ready", "landed", "abandoned", "failed"), required=True)
    p.add_argument("--note")
    p.set_defaults(func=cmd_done)

    p = sub.add_parser("retry", help="forget an attempt so the next tick starts it again")
    p.add_argument("--commit")
    p.set_defaults(func=cmd_retry)

    p = sub.add_parser("notify", help="send a Telegram message")
    p.add_argument("--test", action="store_true", help="label the message as a test")
    p.add_argument("text", nargs="*")
    p.set_defaults(func=cmd_notify)

    args = parser.parse_args()
    return args.func(args) or 0


if __name__ == "__main__":
    sys.exit(main())
