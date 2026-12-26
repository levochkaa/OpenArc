#!/usr/bin/env -S python3 -I
"""Keeps OpenArc's vendored GPUI on the GPUI of Zed's newest stable release.

Runs on the Mac only; see docs/gpui-updates.md.

Every week script/weekly_updates.py asks this file for the GPUI commit Zed's
newest stable release builds with (the `rev` of `gpui` in its Cargo.toml). When
it is ahead of main's ThirdParty/gpui/GPUI_COMMIT, this file checks which of
OpenArc's patches still apply and vendors it without them in a commit of its
own; the week's agent thread ports them on a branch from that commit
(docs/weekly-updates.md). The commands here:

  status    the current update and the last check (JSON with --json)
  done      the agent finished the update; lets the next one start
  retry     forget an attempt, so the next weekly run starts it again
  notify    send a Telegram message (KODYA_BOT_TOKEN, KODYA_CHAT_ID)

Shares notify and locks with script/chromium_host/chromium_watch.py.
Standard library only; run with python3 -I.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "chromium_host"))
import chromium_watch as common  # noqa: E402 - shares notify, locks and state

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
    commit on main for the update's branch to start from. Returns {"report": text, "commit": sha}."""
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


BRIEF = """\
GPUI {base} -> {commit} ({commits} commits), the GPUI of Zed {tag}
- Zed's release: {release_url}
- GPUI's changes: {compare_url}
- It gets a branch of its own, last, from a commit that already vendors the new GPUI without OpenArc's patches
  (`script/gpui_vendor.sh --pristine`), so ThirdParty/gpui does not build there yet:
  `git switch -c tech/gpui-zed-{tag} {vendored} && git rebase main`
- Follow the gpui-update skill (.claude/skills/gpui-update/SKILL.md): port the patches with script/gpui_port.py, port
  the shell (Desktop/) to GPUI's API changes, update Desktop/Cargo.lock and the credits, build and test for the Mac,
  check that the Windows and Linux targets compile, and run the live checks on all three systems.
- Do not land it on main or publish it without the owner's OK. When it is ready for that OK:
  `script/gpui_watch.py done --result ready`.
- The patches, checked against it in order (`script/gpui_vendor.sh --check`):

{report}
"""


def look(checkout: Path, *, force: bool = False, dry_run: bool = False) -> dict | None:
    """The update to start, if any; logs why not. Raises when GitHub cannot be asked."""
    base = baseline(checkout)
    target, why = pick_target(base)
    with common.locked("gpui-tick", wait=True):
        state = load_state()
        if not dry_run:
            state["last_check"] = common.now()
            state["last_result"] = why
            save_state(state)
    common.log(f"GPUI: {why}")
    if not target:
        return None
    current = state.get("current") or {}
    if current.get("hold"):
        common.log(f"GPUI of Zed {target['tag']}: the update to Zed {current.get('tag')}'s waits for its agent (hold)")
        return None
    attempt = state.get("attempts", {}).get(target["commit"])
    if attempt and not force:
        common.log(f"GPUI {target['commit'][:10]} was already attempted ({attempt.get('result')}); `retry` allows it again")
        return None
    return {**target, "base": base, "label": f"GPUI of Zed {target['tag']}", "from": base[:10]}


def brief(checkout: Path, update: dict, *, dry_run: bool = False) -> str:
    """Vendors the new GPUI first (minutes), and notes the commit and the patch report in `update`."""
    prepared = prepare(checkout, update, dry_run)
    update.update(vendored=prepared["commit"], report=prepared["report"])
    return BRIEF.format(
        base=update["from"], commit=update["commit"], commits=update["commits"], tag=update["tag"],
        release_url=ZED_RELEASE_URL.format(tag=update["tag"]),
        compare_url=GPUI_COMPARE_URL.format(base=update["from"], head=update["commit"][:10]),
        vendored=update["vendored"][:12], report=update["report"],
    )


def begin(update: dict, thread: dict) -> None:
    """Records the update its thread now owns; it holds newer releases until `done`."""
    with common.locked("gpui-tick", wait=True):
        state = load_state()
        state["current"] = {
            "tag": update["tag"], "commit": update["commit"], "base": update["base"], "vendored": update["vendored"],
            "report": update["report"], "result": "open", "hold": True, "started_at": common.now(), "thread": thread,
        }
        state.setdefault("attempts", {})[update["commit"]] = {
            "tag": update["tag"], "started_at": common.now(), "result": "open"}
        save_state(state)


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
    print(f"GPUI {current['commit'][:10]} (Zed {current['tag']}): {args.result}; the next weekly run may start a newer update")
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
    print(f"forgot GPUI {commit[:10]}; the next weekly run starts it again, `script/weekly_updates.py check --only gpui` now")
    return 0


def cmd_notify(args) -> int:
    text = " ".join(args.text)
    if args.test:
        text = f"[TEST] {text or 'OpenArc automation test message; nothing to do.'}"
    return 0 if common.notify(text) else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("status")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_status)

    p = sub.add_parser("done", help="the agent finished; release the hold")
    p.add_argument("--result", choices=("ready", "landed", "abandoned", "failed"), required=True)
    p.add_argument("--note")
    p.set_defaults(func=cmd_done)

    p = sub.add_parser("retry", help="forget an attempt so the next weekly run starts it again")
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
