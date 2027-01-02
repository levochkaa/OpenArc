#!/usr/bin/env python3
"""Keeps OpenArc's Chrome engine on Chrome's newest stable.

Runs on both machines; see docs/chromium-updates.md.

On the Linux build host (a systemd user timer runs `check`):
  check     look for a Chrome stable (macOS, Linux or Windows) newer than the
            engine's Chromium/VERSION and start the update pipeline in its tmux
            session
  run       the pipeline: three-way merge Chromium/chromium_src and rebase
            Chromium/engine/patches onto the new tag, sync the checkouts, then
            prepare, build and package the engine for every target
  status    the last update's status (JSON with --json)
  done      an agent finished the update; lets the next one start
  retry     forget the last attempt so the next check builds it again
  merge     the merge phase alone, between two tags, into a directory

On the Mac (a LaunchAgent runs `mac-tick`):
  mac-tick  push main's engine sources and build tools to the host, read its
            status, start one agent thread per update as soon as it starts and
            pass the pipeline's milestones to that thread
  sync      only the push part of mac-tick

Both:
  notify    send a Telegram message (KODYA_BOT_TOKEN, KODYA_CHAT_ID)

Standard library only; run with python3 -I.
"""

from __future__ import annotations

import argparse
import contextlib
import datetime as dt
import fcntl
import json
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

# Chrome's own release record: every version each platform's stable channel shipped, newest first.
VERSION_HISTORY_URL = "https://versionhistory.googleapis.com/v1/chrome/platforms/{platform}/channels/stable/versions?page_size=5"
# OpenArc's engine targets and their VersionHistory platforms. mac-x64 is the Mac framework's x86_64 build, which
# script/chrome_engine.sh pull merges into a universal framework. Chrome for Android ships tags of its own in between;
# the Android engine takes the desktop's, so that one of them does not rebuild every target.
PLATFORMS = {
    "mac": "mac", "mac-x64": "mac", "linux": "linux", "win": "win64", "win-arm64": "win_arm64", "android": "linux",
}
CHROMIUM_GIT_URL = "https://chromium.googlesource.com/chromium/src.git"
USER_AGENT = "openarc-chromium-watch/2"

IS_MAC = platform.system() == "Darwin"
HOME = Path.home()
TMUX_SESSION = os.environ.get("OPENARC_ENGINE_UPDATE_SESSION", "openarc-chromium-update")
REMOTE_HOST = os.environ.get("OPENARC_BUILD_HOST", "wsl")
# The Mac engine's root on the host holds the update's logs and main's copy; relative to the host's home unless
# absolute.
REMOTE_ROOT = os.environ.get("OPENARC_ENGINE_UPDATE_ROOT", "chrome-engine")
ENGINE_TARGETS = os.environ.get("OPENARC_ENGINE_TARGETS", "mac mac-x64 linux win win-arm64 android").split()
# The branch whose committed engine the automation builds; another one only to try the automation itself.
MAIN_REF = os.environ.get("OPENARC_AUTOMATION_REF", "main")
# The files of the repository the host needs: the engine (Chromium/), its build tools, and the headers
# and icon Chromium/engine/apply.sh copies into the tree. script/chrome_engine.sh pushes the same set.
REPO_PATHS = (
    "Chromium",
    "script/chromium_host",
    "Desktop/openarc-desktop/windows/openarc.ico",
    "Sources/Browser/ChromeEngine/BrowserChromeEngine.h",
    "Sources/Shared/BrowserFairPlayBridgeScript.h",
    "Sources/Shared/BrowserFormObserverScript.h",
    "Sources/Shared/BrowserPasskeyBridgeScript.h",
    "Sources/Shared/BrowserProtectedMediaObserverScript.h",
    "Sources/Shared/BrowserProtectedVideoBridgeScript.h",
)
# Results the pipeline leaves for an agent; the watcher holds further builds until `done` or `retry` releases them.
AGENT_RESULTS = ("built", "conflicts", "failed")
FINAL_RESULTS = AGENT_RESULTS + ("released", "abandoned")
# Results whose update still has an agent working on it.
OPEN_RESULTS = ("running",) + AGENT_RESULTS


# --- paths and small helpers -------------------------------------------------


def state_dir() -> Path:
    if override := os.environ.get("OPENARC_AUTOMATION_STATE_DIR"):
        return Path(override)
    if IS_MAC:
        return HOME / "Library/Application Support/OpenArc-Automation"
    return Path(os.environ.get("XDG_STATE_HOME", HOME / ".local/state")) / "openarc-engine-update"


def host_path(value: str) -> Path:
    path = Path(value)
    return path if path.is_absolute() else HOME / path


def update_root() -> Path:
    return host_path(os.environ.get("OPENARC_ENGINE_UPDATE_ROOT_PATH") or REMOTE_ROOT)


def engine_root(target: str) -> Path:
    """A target's engine root (docs/chromium-build.md): ~/chrome-engine, ~/chrome-engine-mac-x64, ~/chrome-engine-linux,
    ~/chrome-engine-win, ~/chrome-engine-win-arm64, ~/chrome-engine-android."""
    default = "chrome-engine" if target == "mac" else f"chrome-engine-{target}"
    return host_path(os.environ.get(f"OPENARC_ENGINE_ROOT_{target.upper().replace('-', '_')}", default))


def layer_target(target: str) -> str:
    """The target whose patches (Chromium/engine/patches/series) a target takes: CPU variants take the same patches."""
    return {"mac-x64": "mac", "win-arm64": "win"}.get(target, target)


def automation_dir() -> Path:
    """The host's copy of main's engine and build tools (repo/), pushed by the Mac."""
    return update_root() / "openarc/main"


def automation_repo() -> Path:
    return automation_dir() / "repo"


def now() -> str:
    return dt.datetime.now(dt.timezone.utc).astimezone().isoformat(timespec="seconds")


def log(message: str) -> None:
    print(f"[{dt.datetime.now():%F %T}] {message}", flush=True)


def read_json(path: Path, default):
    try:
        return json.loads(path.read_text())
    except (FileNotFoundError, json.JSONDecodeError):
        return default


def write_json(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")
    tmp.replace(path)


@contextlib.contextmanager
def locked(name: str, wait: bool = False):
    """An exclusive lock, so two timer runs never act on the same version."""
    path = state_dir() / f"{name}.lock"
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX if wait else fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            log(f"another {name} run holds {path}; skipping")
            yield False
            return
        yield True


def run(cmd, *, cwd=None, check=True, capture=True, input=None, env=None, timeout=None):
    result = subprocess.run(
        cmd,
        cwd=cwd,
        input=input,
        env=env,
        timeout=timeout,
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.PIPE if capture else None,
    )
    if check and result.returncode != 0:
        err = result.stderr.decode(errors="replace").strip() if capture and result.stderr else ""
        raise RuntimeError(f"{' '.join(map(str, cmd))} exited {result.returncode}: {err[-2000:]}")
    return result


def http_get(url: str, headers: dict | None = None, timeout: int = 60):
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, **(headers or {})})
    return urllib.request.urlopen(request, timeout=timeout)


def version_tuple(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in re.findall(r"\d+", text))


# --- Telegram ----------------------------------------------------------------


def env_value(name: str) -> str:
    """A value from the environment, or from ~/.env, which login shells load."""
    if value := os.environ.get(name):
        return value
    try:
        lines = (HOME / ".env").read_text().splitlines()
    except FileNotFoundError:
        return ""
    for line in lines:
        match = re.match(rf"^\s*(?:export\s+)?{re.escape(name)}=(.*)$", line)
        if match:
            value = match.group(1).strip()
            if len(value) >= 2 and value[0] == value[-1] and value[0] in "'\"":
                value = value[1:-1]
            return value
    return ""


def notify(text: str) -> bool:
    """Sends a Telegram message. Never prints the token; returns False on failure."""
    if os.environ.get("OPENARC_AUTOMATION_NO_NOTIFY") == "1":
        log(f"notify (disabled): {text}")
        return True
    token, chat = env_value("KODYA_BOT_TOKEN"), env_value("KODYA_CHAT_ID")
    if not token or not chat:
        log("notify: KODYA_BOT_TOKEN or KODYA_CHAT_ID is not set; message not sent")
        return False
    data = urllib.parse.urlencode(
        {"chat_id": chat, "text": text[:4000], "disable_web_page_preview": "true"}
    ).encode()
    request = urllib.request.Request(
        f"https://api.telegram.org/bot{token}/sendMessage", data=data, headers={"User-Agent": USER_AGENT}
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            ok = json.load(response).get("ok", False)
    except (urllib.error.URLError, OSError, ValueError) as error:
        # The URL holds the token; report only the error's kind.
        log(f"notify failed: {type(error).__name__} {getattr(error, 'code', '')}")
        return False
    log("notify: sent" if ok else "notify: Telegram refused the message")
    return bool(ok)


# --- release discovery -------------------------------------------------------


def read_version_file(path: Path) -> str:
    return path.read_text().strip()


def load_baseline(explicit: str | None) -> str:
    """The Chromium the engine builds now: main's Chromium/VERSION, pushed by mac-tick."""
    if explicit:
        return explicit
    for path in (automation_repo() / "Chromium/VERSION", Path(__file__).resolve().parents[2] / "Chromium/VERSION"):
        if path.is_file():
            return read_version_file(path)
    raise SystemExit("error: no Chromium/VERSION; run `script/chromium_watch.sh sync` on the Mac")


def stable_versions() -> dict[str, str]:
    """Each target platform's newest stable Chrome, from Chrome's VersionHistory API."""
    found = {}
    for platform in dict.fromkeys(PLATFORMS[target] for target in ENGINE_TARGETS):
        with http_get(VERSION_HISTORY_URL.format(platform=platform), timeout=30) as response:
            versions = [entry["version"] for entry in json.load(response).get("versions", [])]
        if versions:
            found[platform] = max(versions, key=version_tuple)
    return {target: found[PLATFORMS[target]] for target in ENGINE_TARGETS if PLATFORMS[target] in found}


def tag_exists(tag: str) -> bool:
    out = run(["git", "ls-remote", "--tags", CHROMIUM_GIT_URL, f"refs/tags/{tag}"], timeout=60).stdout.decode()
    return bool(out.strip())


def pick_target(stables: dict[str, str], baseline: str) -> str | None:
    """The newest stable of any target platform, when it is newer than the engine. One tag builds every target."""
    if not stables:
        return None
    newest = max(stables.values(), key=version_tuple)
    return newest if version_tuple(newest) > version_tuple(baseline) else None


# --- host checks ------------------------------------------------------------


def tmux_sessions() -> list[str]:
    if not shutil.which("tmux"):
        return []
    result = run(["tmux", "list-sessions", "-F", "#{session_name}"], check=False)
    return result.stdout.decode().split() if result.returncode == 0 else []


def busy_sessions() -> list[str]:
    """The update's own session and script/chrome_engine.sh's (openarc-chrome-engine[-linux|-win])."""
    return [s for s in tmux_sessions() if s == TMUX_SESSION or s.startswith("openarc-chrome-engine")]


def tmux_busy() -> bool:
    return TMUX_SESSION in tmux_sessions()


def status_path() -> Path:
    return state_dir() / "status.json"


def load_status() -> dict:
    return read_json(status_path(), {})


def cmd_check(args) -> int:
    with locked("watch") as ok:
        if not ok:
            return 0
        state = read_json(state_dir() / "state.json", {})
        baseline = load_baseline(args.baseline)
        status = load_status()
        try:
            stables = stable_versions()
        except (urllib.error.URLError, OSError, ValueError, KeyError) as error:
            # Offline or a changed API: try again on the next timer run.
            log(f"release check failed: {type(error).__name__}: {error}")
            return 0
        state["last_check"] = now()
        state["chrome_stable"] = stables
        target = args.target or pick_target(stables, baseline)
        report = {"baseline": baseline, "chrome_stable": stables, "target": target}
        if not args.dry_run:
            write_json(state_dir() / "state.json", state)
        if not target:
            log(f"up to date: {json.dumps(report)}")
            return 0
        try:
            tagged = tag_exists(target)
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            log(f"tag check failed: {error}")
            return 0
        if not tagged:
            log(f"Chrome {target} is out, but Chromium has no tag {target} yet; waiting")
            return 0
        attempts = state.setdefault("attempts", {})
        if status.get("hold") and status.get("key") != target:
            # The agent's thread reads this in `status`; no message of its own.
            log(f"{target} is newer, but {status.get('key')} waits for its agent (hold)")
            return 0
        if target in attempts and not args.force:
            log(f"{target} was already attempted ({attempts[target].get('result', 'started')}); `retry` builds it again")
            return 0
        if busy := busy_sessions():
            log(f"tmux {', '.join(busy)} running; {target} waits for the next check")
            if not args.dry_run:
                return 0
        if args.dry_run:
            print(json.dumps({"dry_run": True, "would_start": target, **report}, indent=2))
            if args.no_pipeline:
                return 0
            # The pipeline's first phases, which change no checkout, in a scratch directory.
            work = Path(tempfile.mkdtemp(prefix="openarc-update-dry-run-"))
            write_json(work / "target.json", {"target": target, "baseline": baseline, "chrome_stable": stables})
            return run_pipeline(work, dry_run=True)
        start_pipeline(target, baseline, stables, state)
        return 0


def start_pipeline(target: str, baseline: str, stables: dict, state: dict) -> None:
    work = state_dir() / "updates" / target
    work.mkdir(parents=True, exist_ok=True)
    write_json(work / "target.json", {"target": target, "baseline": baseline, "chrome_stable": stables})
    logs = update_root() / "logs"
    logs.mkdir(parents=True, exist_ok=True)
    log_path = logs / f"update-{target}.log"
    (logs / "latest-update.log").unlink(missing_ok=True)
    (logs / "latest-update.log").symlink_to(log_path.name)
    state.setdefault("attempts", {})[target] = {"started_at": now(), "result": "started"}
    write_json(state_dir() / "state.json", state)
    write_json(
        status_path(),
        {
            "key": target,
            "chromium_tag": target,
            "base": baseline,
            "chrome_stable": stables,
            "targets": ENGINE_TARGETS,
            "phase": "queued",
            "result": "running",
            "hold": False,
            "log": str(log_path),
            "work_dir": str(work),
            "started_at": now(),
            "timings": {},
        },
    )
    me = Path(__file__).resolve()
    inner = (
        f"{shlex.quote(sys.executable)} -I {shlex.quote(str(me))} run --work {shlex.quote(str(work))}"
        f" > {shlex.quote(str(log_path))} 2>&1; echo exit $? >> {shlex.quote(str(log_path))}"
    )
    cmd = ["tmux", "new-session", "-d", "-s", TMUX_SESSION, inner]
    # A tmux server started by a systemd service would die with it; a scope of its own keeps the build running after
    # the check exits.
    if os.environ.get("INVOCATION_ID") and shutil.which("systemd-run"):
        cmd = ["systemd-run", "--user", "--scope", "--quiet", "--collect", f"--unit=openarc-engine-update-{int(time.time())}"] + cmd
    run(cmd)
    log(f"started the update to Chromium {target} in tmux {TMUX_SESSION}, log {log_path}")


# --- the merge: overrides three ways, patches rebased -------------------------


def override_files(root: Path) -> list[str]:
    return sorted(
        str(p.relative_to(root)) for p in root.rglob("*") if p.is_file() and p.name not in (".gitkeep", ".DS_Store")
    )


def git_show(repo: Path, rev: str, path: str) -> bytes | None:
    result = run(["git", "-C", str(repo), "show", f"{rev}:{path}"], check=False)
    return result.stdout if result.returncode == 0 else None


def tree_version(src: Path, rev: str) -> str:
    text = git_show(src, rev, "chrome/VERSION") or b""
    return ".".join(m.decode() for m in re.findall(rb"=(\d+)", text))


def merge_tree() -> Path:
    """The checkout whose src repository the merge reads; every target's checkout holds the same tags."""
    for target in ENGINE_TARGETS:
        src = engine_root(target) / "chromium/src"
        if (src / ".git").exists():
            return src
    raise RuntimeError("no engine checkout on this host; run script/chrome_engine.sh fetch")


def resolve_tag(src: Path, tag: str, ref: str) -> str:
    """A revision of src at Chromium `tag`: its tag when the checkout has it, else the tag's objects fetched into
    `ref` (a shallow fetch; the working tree stays as it is)."""
    if tree_version(src, "HEAD") == tag:
        rev = "HEAD"
    elif run(["git", "-C", str(src), "rev-parse", "--verify", "-q", f"refs/tags/{tag}^{{commit}}"], check=False).returncode == 0:
        rev = f"refs/tags/{tag}"
    elif tree_version(src, ref) == tag:
        rev = ref
    else:
        log(f"fetching Chromium {tag} into {ref}")
        run(["git", "-C", str(src), "fetch", "-q", "--depth=1", "--no-tags", "origin", f"+refs/tags/{tag}:{ref}"],
            capture=False, timeout=3600)
        rev = ref
    found = tree_version(src, rev)
    if found != tag:
        raise RuntimeError(f"{rev} in {src} is Chromium {found}, not {tag}")
    return rev


def merge_overrides(ours: Path, src: Path, base_rev: str, new_rev: str, out: Path) -> dict:
    """Three-way merges each override (ours) from the file at the old tag (base) onto the file at the new tag (theirs).

    out/merged: the new Chromium/chromium_src for the repository, conflicts left with diff3 markers. out/build: the
    files the build applies; a conflicting override is left out, so the build keeps the upstream file. out/base and
    out/theirs: the two upstream files, for the agent's diffs.
    """
    dirs = {name: out / name for name in ("merged", "build", "base", "theirs")}
    for d in dirs.values():
        if d.exists():
            shutil.rmtree(d)
    files = []
    for rel in override_files(ours):
        entry = {"path": rel}
        o = (ours / rel).read_bytes()
        b, t = git_show(src, base_rev, rel), git_show(src, new_rev, rel)
        for name, data in (("base", b), ("theirs", t)):
            if data is not None:
                (dirs[name] / rel).parent.mkdir(parents=True, exist_ok=True)
                (dirs[name] / rel).write_bytes(data)
        result, applies = o, True
        if t is None and b is None:
            # Never upstream: a file of OpenArc's own (openarc_boost_colors.cc).
            entry["state"] = "openarc-own"
        elif t is None:
            entry["state"] = "removed-upstream"
            applies = False
        elif b is None:
            entry["state"] = "no-base"
            applies = False
        elif b == t:
            entry["state"] = "upstream-unchanged"
        elif o == t:
            entry["state"] = "same-as-upstream"
        else:
            merged, conflicts = merge_file(o, b, t)
            result = merged
            if conflicts:
                entry.update(state="conflict", hunks=conflicts)
                applies = False
            else:
                entry["state"] = "merged"
        entry["conflict"] = not applies
        for name, write in (("merged", True), ("build", applies)):
            if write:
                (dirs[name] / rel).parent.mkdir(parents=True, exist_ok=True)
                (dirs[name] / rel).write_bytes(result)
        files.append(entry)
    return {"files": files, "conflicts": [f["path"] for f in files if f["conflict"]]}


def merge_file(ours: bytes, base: bytes, theirs: bytes) -> tuple[bytes, int]:
    """git merge-file --diff3: the merged text and the number of conflicts."""
    with tempfile.TemporaryDirectory() as tmp:
        paths = []
        for name, data in (("ours", ours), ("base", base), ("theirs", theirs)):
            path = Path(tmp, name)
            path.write_bytes(data)
            paths.append(str(path))
        proc = run(
            ["git", "merge-file", "-p", "--diff3", "-L", "openarc", "-L", "old-upstream", "-L", "new-upstream", *paths],
            check=False,
        )
    if proc.returncode < 0 or proc.returncode > 127:
        raise RuntimeError(f"git merge-file failed: {proc.stderr.decode(errors='replace')}")
    return proc.stdout, proc.returncode


def read_series(patches: Path) -> list[tuple[str, list[str]]]:
    """Chromium/engine/patches/series: each patch with the targets it is for (all when it names none)."""
    entries = []
    for line in (patches / "series").read_text().splitlines():
        words = line.split("#", 1)[0].split()
        if words:
            entries.append((words[0], words[1:] or list(PLATFORMS)))
    return entries


def patch_files(text: bytes) -> list[str]:
    """The files a patch touches, from its ---/+++ headers (a patch may have no `diff --git` lines)."""
    files: list[str] = []
    for old, new in re.findall(rb"^--- (\S+)[^\n]*\n\+\+\+ (\S+)", text, re.M):
        for name in (new, old):
            if name != b"/dev/null":
                path = re.sub(r"^[ab]/", "", name.decode())
                if path not in files:
                    files.append(path)
                break
    return files


def patch_preamble(text: bytes) -> bytes:
    """What precedes the first diff (a licence, a note), kept in a rebased patch."""
    match = re.search(rb"^(diff --git |--- )", text, re.M)
    return text[: match.start()] if match else b""


def apply_patch(files: dict[str, bytes | None], patch: bytes) -> dict[str, bytes | None] | None:
    """The files after `patch`, applied to their given contents; None when it does not apply."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp, "tree")
        root.mkdir()
        run(["git", "init", "-q", str(root)])
        for rel, data in files.items():
            if data is not None:
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_bytes(data)
        Path(tmp, "p.patch").write_bytes(patch)
        if run(["git", "apply", str(Path(tmp, "p.patch"))], cwd=root, check=False).returncode != 0:
            return None
        return {rel: (root / rel).read_bytes() if (root / rel).is_file() else None for rel in files}


def diff_files(before: dict[str, bytes | None], after: dict[str, bytes | None]) -> bytes:
    """A git-style patch (a/ and b/ prefixes) from before to after."""
    with tempfile.TemporaryDirectory() as tmp:
        for side, files in (("a", before), ("b", after)):
            Path(tmp, side).mkdir()
            for rel, data in files.items():
                if data is not None:
                    (Path(tmp, side) / rel).parent.mkdir(parents=True, exist_ok=True)
                    (Path(tmp, side) / rel).write_bytes(data)
        proc = run(["git", "diff", "--no-index", "--no-prefix", "--no-color", "--no-ext-diff", "a", "b"], cwd=tmp, check=False)
    if proc.returncode not in (0, 1):
        raise RuntimeError(f"git diff failed: {proc.stderr.decode(errors='replace')}")
    return proc.stdout


def rebase_patches(patches: Path, src: Path, base_rev: str, new_rev: str, out: Path, name: str, targets: list[str]) -> dict:
    """Moves a folder of patches (Chromium/engine/patches, or android/patches beside it) from the old tag to the new one.

    Each target applies its patches in series order, so each target's series is replayed on its own: patch k at the
    old tag (old_before -> old_after) is three-way merged onto the new tag's state after patches 1..k-1 (new_before),
    file by file, and diffed again. out/<name> is the new folder (series and every patch, rebased ones
    replaced); a patch that conflicts keeps its old text there, and out/patch-conflicts/<patch>/ holds each of
    its files merged with diff3 markers, beside <file>.before, the file the patch applies to at the new tag. A patch whose files upstream did not touch stays as it is.
    """
    new_dir, conflicts_dir = out / name, out / name.replace("patches", "patch-conflicts")
    for d in (new_dir, conflicts_dir):
        if d.exists():
            shutil.rmtree(d)
    shutil.copytree(patches, new_dir)
    series = read_series(patches)
    results: dict[str, dict] = {}
    groups: dict[tuple[str, ...], list[str]] = {}
    for target in targets:
        names = tuple(patch for patch, wanted in series if layer_target(target) in wanted)
        groups.setdefault(names, []).append(target)
    for names, group in groups.items():
        old_state: dict[str, bytes | None] = {}
        new_state: dict[str, bytes | None] = {}
        for patch in names:
            text = (patches / patch).read_bytes()
            files = patch_files(text)
            for rel in files:
                if rel not in old_state:
                    old_state[rel] = git_show(src, base_rev, rel)
                if rel not in new_state:
                    new_state[rel] = git_show(src, new_rev, rel)
            old_before = {rel: old_state[rel] for rel in files}
            new_before = {rel: new_state[rel] for rel in files}
            old_after = apply_patch(old_before, text)
            entry = {"patch": patch, "targets": group, "files": files}
            if old_after is None:
                # The patch does not fit the old tag: Chromium/VERSION and the patch disagree.
                entry["state"] = "not-at-base"
                new_after = new_before
                old_after = old_before
            elif old_before == new_before:
                entry["state"] = "upstream-unchanged"
                new_after = apply_patch(new_before, text)
            else:
                new_after, conflicted = {}, []
                for rel in files:
                    o, b, t = old_after[rel], old_before[rel], new_before[rel]
                    if o == b:
                        new_after[rel] = t
                    elif b == t or (b is None and t is None):
                        # Upstream left the file as it was (or it is the patch's own new file).
                        new_after[rel] = o
                    elif b is None or t is None or o is None:
                        conflicted.append(rel)
                        new_after[rel] = t
                    else:
                        merged, count = merge_file(o, b, t)
                        new_after[rel] = merged
                        if count:
                            conflicted.append(rel)
                            (conflicts_dir / patch / rel).parent.mkdir(parents=True, exist_ok=True)
                            (conflicts_dir / patch / rel).write_bytes(merged)
                            # What the patch applies to at the new tag (the patches before it applied).
                            (conflicts_dir / patch / f"{rel}.before").write_bytes(t)
                if conflicted:
                    entry.update(state="conflict", conflicts=conflicted)
                    new_after = new_before
                else:
                    rebased = patch_preamble(text) + diff_files(new_before, new_after)
                    entry["state"] = "rebased"
                    previous = results.get(patch, {}).get("rebased")
                    if previous is not None and previous != rebased:
                        entry.update(state="conflict", conflicts=["differs between targets"])
                    else:
                        entry["rebased"] = rebased
                        (new_dir / patch).write_bytes(rebased)
            old_state.update(old_after)
            new_state.update(new_after or new_before)
            if patch in results:
                results[patch]["targets"] = sorted(set(results[patch]["targets"]) | set(group))
                if entry["state"] in ("conflict", "not-at-base"):
                    results[patch].update({k: v for k, v in entry.items() if k != "targets"})
            else:
                results[patch] = entry
    report = [{**{k: v for k, v in entry.items() if k != "rebased"}, "patch": f"{name}/{patch}"} for patch, entry in results.items()]
    return {
        "patches": report,
        "conflicts": [e["patch"] for e in report if e["state"] in ("conflict", "not-at-base")],
    }


def merge_all(engine: Path, src: Path, base_rev: str, new_rev: str, out: Path) -> dict:
    """`engine`: the repository's Chromium folder."""
    merged = merge_overrides(engine / "chromium_src", src, base_rev, new_rev, out)
    rebased = {"patches": [], "conflicts": []}
    for name, folder, targets in (
        ("patches", engine / "engine/patches", [target for target in ENGINE_TARGETS if target != "android"]),
        ("android-patches", engine / "engine/android/patches", [target for target in ENGINE_TARGETS if target == "android"]),
    ):
        if targets:
            result = rebase_patches(folder, src, base_rev, new_rev, out, name, targets)
            rebased = {key: rebased[key] + result[key] for key in rebased}
    report = {
        "files": merged["files"],
        "patches": rebased["patches"],
        "override_conflicts": merged["conflicts"],
        "patch_conflicts": rebased["conflicts"],
        "conflicts": merged["conflicts"] + rebased["conflicts"],
    }
    write_json(out / "merge.json", report)
    return report


def cmd_merge(args) -> int:
    repo = host_path(args.repo) if args.repo else automation_repo()
    src = host_path(args.src) if args.src else merge_tree()
    base_rev = resolve_tag(src, args.base, "refs/openarc/base")
    new_rev = resolve_tag(src, args.new, "refs/openarc/next")
    report = merge_all(repo / "Chromium", src, base_rev, new_rev, Path(args.out))
    for f in report["files"]:
        print(f"{f['state']:20} {f['path']}")
    for p in report["patches"]:
        print(f"{p['state']:20} {p['patch']}")
    return 1 if report["conflicts"] else 0


# --- the pipeline ------------------------------------------------------------


class StepFailed(Exception):
    pass


def cmd_run(args) -> int:
    return run_pipeline(Path(args.work), dry_run=False)


def run_pipeline(work: Path, dry_run: bool) -> int:
    spec = read_json(work / "target.json", None)
    if not spec:
        raise SystemExit(f"error: no {work / 'target.json'}")
    target, baseline = spec["target"], spec["baseline"]
    status = {"timings": {}} if dry_run else load_status()
    status.setdefault("timings", {})
    repo = Path(os.environ.get("OPENARC_WATCH_REPO") or automation_repo())
    overrides, patches = repo / "Chromium/chromium_src", repo / "Chromium/engine/patches"
    engine_build = repo / "script/chromium_host/engine_build.sh"
    if not overrides.is_dir() or not (patches / "series").is_file() or not engine_build.is_file():
        log(f"error: no engine sources in {repo}; run `script/chromium_watch.sh sync` on the Mac")
        return 1

    def save(**fields):
        status.update(fields)
        write_json(work / "dry-run-status.json" if dry_run else status_path(), status)

    def engine(command: str, engine_target: str) -> None:
        env = dict(
            os.environ,
            CHROME_ENGINE_TARGET=engine_target,
            CHROME_ENGINE_ROOT=str(engine_root(engine_target)),
            CHROME_ENGINE_LINUX_ROOT=str(engine_root("linux")),
            CHROME_ENGINE_MAC_ROOT=str(engine_root("mac")),
            CHROMIUM_TAG=target,
            OPENARC_ENGINE_REPO=str(repo),
            OPENARC_OVERRIDES_DIR=str(work / "build"),
            OPENARC_ENGINE_PATCHES_DIR=str(work / "patches"),
            OPENARC_ENGINE_ANDROID_PATCHES_DIR=str(work / "android-patches"),
        )
        if jobs := os.environ.get("OPENARC_ENGINE_NINJA_JOBS"):
            env["NINJA_JOBS"] = jobs
        log(f"engine_build.sh {command} ({engine_target})")
        if subprocess.run(["bash", str(engine_build), command], env=env).returncode != 0:
            raise StepFailed(f"{command} {engine_target}")

    @contextlib.contextmanager
    def phase(name: str):
        save(phase=name)
        log(f"=== phase {name}")
        started = time.time()
        yield
        status["timings"][name] = round(time.time() - started)
        save()

    try:
        with phase("resolve"):
            src = merge_tree()
            base_rev = resolve_tag(src, baseline, "refs/openarc/base")
            new_rev = resolve_tag(src, target, "refs/openarc/next")
        with phase("merge"):
            report = merge_all(repo / "Chromium", src, base_rev, new_rev, work)
            save(merge=report["files"], patches=report["patches"], conflicts=report["conflicts"],
                 merged_dir=str(work / "merged"), patches_dir=str(work / "patches"))
            log(f"merge: {len(report['files'])} overrides, {len(report['patches'])} patches, "
                f"conflicts: {report['conflicts'] or 'none'}")
        if dry_run:
            print(json.dumps({"dry_run": "stopped before fetch", "work_dir": str(work),
                              **{k: v for k, v in status.items() if k not in ('merge', 'patches')},
                              "merge": {f["path"]: f["state"] for f in report["files"]},
                              "patches": {p["patch"]: p["state"] for p in report["patches"]}}, indent=2))
            return 0
        # Linux and Windows share one checkout, as do the two Mac builds; Android has its own.
        checkouts = {}
        for engine_target in ENGINE_TARGETS:
            group = {"win": "linux"}.get(layer_target(engine_target), layer_target(engine_target))
            checkouts.setdefault(group, engine_target)
        for engine_target in checkouts.values():
            with phase(f"fetch-{engine_target}"):
                engine("fetch", engine_target)
        if report["patch_conflicts"]:
            # The layer needs its patches: the agent resolves them first, then builds.
            save(note="patches conflict; the engine was not built")
            raise_conflicts = True
        else:
            raise_conflicts = False
            dists = {}
            for engine_target in ENGINE_TARGETS:
                for command in ("prepare", "build", "package"):
                    with phase(f"{command}-{engine_target}"):
                        engine(command, engine_target)
                dists[engine_target] = str(engine_root(engine_target) / "artifacts/dist")
                save(dists=dists)
    except Exception as error:  # noqa: BLE001 - every failure must reach the status and the owner
        failed_phase = status.get("phase")
        if dry_run:
            log(f"dry run failed in {failed_phase}: {error}")
            return 1
        # The agent's thread fixes the cause and runs `retry`; until then no newer update starts over this one.
        save(result="failed", error=str(error)[-1500:], failed_phase=failed_phase, finished_at=now(), hold=True)
        mark_attempt(status["key"], "failed")
        log(f"failed in {failed_phase}; the Mac passes it to the agent thread")
        return 1
    result = "conflicts" if status.get("conflicts") or raise_conflicts else "built"
    save(result=result, phase="waiting-for-agent", hold=True, finished_at=now())
    mark_attempt(status["key"], result)
    log(f"done: {result}; the Mac passes it to the agent thread")
    return 0


def mark_attempt(key: str, result: str) -> None:
    state_file = state_dir() / "state.json"
    state = read_json(state_file, {})
    state.setdefault("attempts", {}).setdefault(key, {}).update(result=result, finished_at=now())
    write_json(state_file, state)


def cmd_status(args) -> int:
    status = load_status()
    status["tmux_running"] = tmux_busy()
    state = read_json(state_dir() / "state.json", {})
    status["last_check"] = state.get("last_check")
    status["chrome_stable"] = state.get("chrome_stable") or status.get("chrome_stable")
    if args.json:
        print(json.dumps(status, indent=2, sort_keys=True))
        return 0
    if not status.get("key"):
        print(f"no update yet; last check {status['last_check']}, Chrome stable {status['chrome_stable']}")
        return 0
    print(f"update      Chromium {status.get('base')} -> {status.get('chromium_tag')}")
    print(f"phase       {status.get('phase')}  result {status.get('result')}  hold {status.get('hold')}")
    print(f"log         {status.get('log')}")
    print(f"work dir    {status.get('work_dir')}")
    print(f"conflicts   {', '.join(status.get('conflicts') or []) or 'none'}")
    print(f"dists       {status.get('dists')}")
    print(f"timings     {status.get('timings')}")
    print(f"last check  {status['last_check']}  Chrome stable {status['chrome_stable']}")
    return 0


def cmd_done(args) -> int:
    with locked("watch", wait=True):
        status = load_status()
        if not status.get("key"):
            raise SystemExit("error: no update in progress")
        status.update(result=args.result, hold=False, phase="done", closed_at=now())
        if args.note:
            status["note"] = args.note
        write_json(status_path(), status)
        mark_attempt(status["key"], args.result)
    print(f"{status['key']}: {args.result}; the next check may start a newer update")
    return 0


def cmd_retry(args) -> int:
    with locked("watch", wait=True):
        state_file = state_dir() / "state.json"
        state = read_json(state_file, {})
        key = args.key or load_status().get("key")
        state.get("attempts", {}).pop(key, None)
        write_json(state_file, state)
        status = load_status()
        if status.get("key") == key:
            status["hold"] = False
            write_json(status_path(), status)
    print(f"forgot {key}; the next check builds it again")
    return 0


# --- the Mac side ------------------------------------------------------------


def primary_checkout() -> Path:
    here = Path(__file__).resolve().parent
    common = run(["git", "-C", str(here), "rev-parse", "--path-format=absolute", "--git-common-dir"]).stdout.decode().strip()
    return Path(common).parent


def remote_path(*parts: str) -> str:
    """A host path for rsync and ssh, relative to the host's home unless absolute."""
    return "/".join((REMOTE_ROOT,) + parts)


def ssh(command: str, *, check=True, input=None, timeout=120):
    return run(
        ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=15", REMOTE_HOST, command],
        check=check, input=input, timeout=timeout,
    )


def remote_watch(args: str) -> str:
    script = shlex.quote(remote_path("openarc/main/repo/script/chromium_host/chromium_watch.py"))
    root = REMOTE_ROOT if REMOTE_ROOT.startswith("/") else f"$HOME/{REMOTE_ROOT}"
    env = f'OPENARC_ENGINE_UPDATE_ROOT="{root}"'
    if remote_state := os.environ.get("OPENARC_AUTOMATION_REMOTE_STATE_DIR"):
        env += f" OPENARC_AUTOMATION_STATE_DIR={shlex.quote(remote_state)}"
    # bash -lc: the host's login profile loads ~/.env and PATH.
    return f"bash -lc {shlex.quote(f'{env} python3 -I {script} {args}')}"


def mac_state_file() -> Path:
    return state_dir() / "engine-update.json"


def main_fingerprint(checkout: Path) -> dict:
    trees = {}
    for path in REPO_PATHS:
        trees[path] = run(["git", "-C", str(checkout), "rev-parse", f"{MAIN_REF}:{path}"]).stdout.decode().strip()
    version = run(["git", "-C", str(checkout), "show", f"{MAIN_REF}:Chromium/VERSION"], check=False)
    baseline = version.stdout.decode().strip() if version.returncode == 0 else None
    return {"trees": trees, "baseline": baseline}


def sync_main(checkout: Path, dry_run: bool) -> bool:
    """Pushes main's engine (Chromium/), build tools and what apply.sh copies (committed files only) to the
    host's openarc/main/repo, at their repository paths."""
    state = read_json(mac_state_file(), {})
    try:
        fingerprint = main_fingerprint(checkout)
    except RuntimeError as error:
        log(f"main has no engine sources yet; nothing to sync ({str(error)[:200]})")
        return False
    if not fingerprint["baseline"]:
        log("main has no Chromium/VERSION; nothing to sync")
        return False
    if state.get("synced") == fingerprint:
        return False
    if dry_run:
        log(f"dry run: would push main ({fingerprint['trees']}), Chromium {fingerprint['baseline']}")
        return True
    with tempfile.TemporaryDirectory() as tmp:
        archive = run(["git", "-C", str(checkout), "archive", "--format=tar", MAIN_REF, *REPO_PATHS]).stdout
        tar_path = Path(tmp, "main.tar")
        tar_path.write_bytes(archive)
        repo = Path(tmp, "repo")
        repo.mkdir()
        with tarfile.open(tar_path) as tar:
            try:
                tar.extractall(repo, filter="data")
            except TypeError:  # Python without extraction filters
                tar.extractall(repo)
        ssh(f"mkdir -p {shlex.quote(remote_path('openarc/main'))}")
        run(["rsync", "-a", "--delete", f"{repo}/", f"{REMOTE_HOST}:{remote_path('openarc/main/repo')}/"])
    state["synced"] = fingerprint
    state["synced_at"] = now()
    write_json(mac_state_file(), state)
    log(f"pushed main (Chromium {fingerprint['baseline']}) to {REMOTE_HOST}")
    return True


THREAD_PROMPT = """\
OpenArc's Chromium update started on the Linux build host.

- Update: Chromium {base} -> {chromium_tag} (Chrome stable: {stables})
- Host now: phase {phase}, result {result}
- Conflicts so far (overrides and engine patches): {conflicts}
- Host log: {log}

You own this update from start to finish. Follow the engine-update skill
(.claude/skills/engine-update/SKILL.md) and its Chromium part
(.claude/skills/engine-update/chromium.md): resolve the conflicts as soon as
the merge phase lists them, while the host syncs and builds; fix every failure
of the host pipeline (fetch, prepare, build, package for mac, mac-x64, linux, win, win-arm64 and
android)
and of the app build; then verify, publish a Beta release and message the
owner. The Mac sends the pipeline's milestones (merge done, build failed,
build finished) to this thread. Publish the Beta without asking; Windows waits
for the owner's signature and joins the release when it is there. Message the
owner on Telegram only to ask for that signature, when the Beta is out, or when
you are blocked. Never promote it to the stable channel
without the owner's OK.
"""


def start_thread(checkout: Path, status: dict, dry_run: bool) -> dict | None:
    prompt = THREAD_PROMPT.format(
        base=status.get("base"),
        chromium_tag=status.get("chromium_tag"),
        stables=", ".join(f"{k} {v}" for k, v in (status.get("chrome_stable") or {}).items()) or "?",
        phase=status.get("phase"),
        result=status.get("result"),
        conflicts=", ".join(status.get("conflicts") or []) or "none",
        log=status.get("log"),
    )
    return start_agent_thread(
        checkout,
        title=f"Chromium {status.get('chromium_tag')} update",
        branch=f"tech/chromium-{status.get('chromium_tag')}",
        prompt=prompt,
        dry_run=dry_run,
    )


def start_agent_thread(
    checkout: Path, *, title: str, branch: str, prompt: str, dry_run: bool, base: str = "main"
) -> dict | None:
    """Starts a T3 thread in a new worktree on `branch` from `base` (main, or a commit prepared on it); returns
    t3's JSON (threadId, link). Also used by script/weekly_updates.py."""
    t3 = os.environ.get("OPENARC_T3_BIN") or shutil.which("t3") or "t3"
    cmd = [t3, "thread", "start", "--json", "--title", title, "--worktree", base, "--branch", branch, str(checkout), "-"]
    if dry_run:
        log(f"dry run: would run {shlex.join(cmd)} with the prompt:\n{prompt}")
        return None
    out = run(cmd, input=prompt.encode(), timeout=180).stdout.decode()
    try:
        info = json.loads(out)
    except json.JSONDecodeError:
        info = {"output": out.strip()}
    # `thread start --json` prints no link; `thread show` has it, for the owner's message.
    if info.get("threadId") and not info.get("link"):
        shown = run([t3, "thread", "show", "--json", "--messages", "0", info["threadId"]], check=False, timeout=60)
        with contextlib.suppress(json.JSONDecodeError, AttributeError):
            if link := json.loads(shown.stdout.decode()).get("thread", {}).get("link"):
                info["link"] = link
    return info


def pipeline_events(status: dict) -> list[tuple[str, str]]:
    """The milestones of the host's current run the agent acts on, as (id, message).
    Ids carry the run's start, so a retried run reports again."""
    run_id = status.get("started_at", "")
    events = []
    conflicts = status.get("conflicts") or []
    if conflicts:
        events.append((
            f"{run_id} conflicts {','.join(sorted(conflicts))}",
            "The host's merge left these for you; resolve them now, the host keeps syncing and building with the "
            f"upstream files: {', '.join(conflicts)}. `script/chromium_watch.sh merged` brings the merged overrides "
            "and rebased patches here. A conflicting engine patch (patches/..., android-patches/...) stops the build until you resolve it.",
        ))
    result = status.get("result")
    if result == "failed":
        events.append((
            f"{run_id} failed",
            f"The host pipeline failed in {status.get('failed_phase') or status.get('phase')}: "
            f"{(status.get('error') or '').strip()[-300:]}\n"
            "Read `LINES_SHOWN=200 script/chromium_watch.sh log`, fix the cause, land it on main, "
            "`script/chromium_watch.sh sync`, `retry` and `check`.",
        ))
    elif result in ("built", "conflicts"):
        events.append((
            f"{run_id} {result}",
            f"The host finished: {result}"
            f"{' (conflicting overrides were built from upstream; conflicting patches stop the build)' if result == 'conflicts' else ''}. "
            "Continue with the skill: rebuild if you changed overrides or patches, then pull, build, test, smoke, Beta.",
        ))
    return events


def send_to_thread(thread_id: str, event_id: str, message: str, dry_run: bool) -> None:
    """Into the running turn of a busy thread when the Mac has `t3-steer`; `t3 thread send` waits for the turn to end.
    The event's id keeps a retry from arriving twice."""
    steer = Path.home() / ".local/bin/t3-steer"
    if steer.exists():
        cmd = [str(steer), thread_id, "--id", f"chromium-watch/{event_id}"]
    else:
        cmd = [os.environ.get("OPENARC_T3_BIN") or shutil.which("t3") or "t3", "thread", "send", thread_id, "-"]
    if dry_run:
        log(f"dry run: would run {shlex.join(cmd)}: {message}")
        return
    run(cmd, input=f"[chromium-watch] {message}".encode(), timeout=300)


def cmd_mac_tick(args) -> int:
    with locked("engine-mac-tick") as ok:
        if not ok:
            return 0
        checkout = primary_checkout()
        try:
            raw = ssh(remote_watch("status --json"), timeout=60).stdout.decode()
            status = json.loads(raw)
        except (RuntimeError, subprocess.TimeoutExpired, json.JSONDecodeError) as error:
            # The host sleeps or the watcher is not installed yet.
            log(f"host status unavailable: {str(error)[:300]}")
            status = None
        busy = bool(status and (status.get("tmux_running") or status.get("result") == "running"))
        if status is None or not busy:
            try:
                sync_main(checkout, args.dry_run)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                log(f"sync failed: {str(error)[:300]}")
        if not status or not status.get("key") or status.get("result") not in OPEN_RESULTS:
            if status:
                log(f"host: {status.get('key') or 'no update'} {status.get('phase') or ''} {status.get('result') or ''}")
            return 0
        state = read_json(mac_state_file(), {})
        threads = state.setdefault("threads", {})
        key = status["key"]
        if key not in threads:
            try:
                info = start_thread(checkout, status, args.dry_run)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                failures = state.get("thread_failures", 0) + 1
                state["thread_failures"] = failures
                write_json(mac_state_file(), state)
                log(f"t3 thread start failed ({failures}): {str(error)[:500]}")
                if failures == 3:
                    notify(
                        f"OpenArc: the update to Chromium {status.get('chromium_tag')} started, but its agent "
                        f"thread failed to start 3 times: {str(error)[:300]}"
                    )
                return 1
            if args.dry_run:
                return 0
            link = info.get("link") or info.get("threadId") or info.get("output", "")
            # What the prompt already told the thread is not sent again.
            sent = [event_id for event_id, _ in pipeline_events(status)]
            threads[key] = {"started_at": now(), "thread": info, "sent": sent}
            state["thread_failures"] = 0
            write_json(mac_state_file(), state)
            notify(
                f"OpenArc: started the update to Chromium {status.get('chromium_tag')} "
                f"from {status.get('base')}. Agent thread: {link}"
            )
            log(f"started agent thread for {key}: {link}")
            return 0
        entry = threads[key]
        thread_id = entry.get("thread", {}).get("threadId")
        if not thread_id:
            return 0
        sent = entry.setdefault("sent", [])
        for event_id, message in pipeline_events(status):
            if event_id in sent:
                continue
            try:
                send_to_thread(thread_id, event_id, message, args.dry_run)
            except (RuntimeError, subprocess.TimeoutExpired) as error:
                log(f"sending to {thread_id} failed: {str(error)[:300]}")
                return 1
            if args.dry_run:
                continue
            sent.append(event_id)
            write_json(mac_state_file(), state)
            log(f"sent to {thread_id}: {event_id}")
        return 0


def cmd_sync(args) -> int:
    sync_main(primary_checkout(), args.dry_run) or log("host copy is current")
    return 0


def cmd_notify(args) -> int:
    text = " ".join(args.text)
    if args.test:
        text = f"[TEST] {text or 'OpenArc automation test message; nothing to do.'}"
    return 0 if notify(text) else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("check", help="look for a newer Chrome stable and start the pipeline")
    p.add_argument("--dry-run", action="store_true", help="report what would start and run the merge; change no checkout")
    p.add_argument("--baseline", help="pretend the engine builds this Chromium (e.g. 158.0.8127.89)")
    p.add_argument("--target", help="update to this Chromium tag instead of the newest stable")
    p.add_argument("--force", action="store_true", help="start even if this version was attempted")
    p.add_argument("--no-pipeline", action="store_true", help="with --dry-run: skip the merge")
    p.set_defaults(func=cmd_check)

    p = sub.add_parser("run", help="the pipeline (started by check in tmux)")
    p.add_argument("--work", required=True)
    p.set_defaults(func=cmd_run)

    p = sub.add_parser("status")
    p.add_argument("--json", action="store_true")
    p.set_defaults(func=cmd_status)

    p = sub.add_parser("done", help="the agent finished; release the hold")
    p.add_argument("--result", choices=("released", "abandoned", "failed"), required=True)
    p.add_argument("--note")
    p.set_defaults(func=cmd_done)

    p = sub.add_parser("retry", help="forget an attempt so check builds it again")
    p.add_argument("--key")
    p.set_defaults(func=cmd_retry)

    p = sub.add_parser("merge", help="merge overrides and rebase patches from one tag to another")
    p.add_argument("--base", required=True, help="the Chromium tag the overrides and patches are at")
    p.add_argument("--new", required=True, help="the Chromium tag to move them to")
    p.add_argument("--out", required=True)
    p.add_argument("--repo", help="the repository copy with Chromium/, home-relative unless absolute (default: main's copy on this host)")
    p.add_argument("--src", help="a Chromium src checkout (default: an engine checkout)")
    p.set_defaults(func=cmd_merge)

    p = sub.add_parser("mac-tick", help="Mac: sync, read the host status, start agent threads")
    p.add_argument("--dry-run", action="store_true")
    p.set_defaults(func=cmd_mac_tick)

    p = sub.add_parser("sync", help="Mac: push main's engine and tools to the host")
    p.add_argument("--dry-run", action="store_true")
    p.set_defaults(func=cmd_sync)

    p = sub.add_parser("notify", help="send a Telegram message")
    p.add_argument("--test", action="store_true", help="label the message as a test")
    p.add_argument("text", nargs="*")
    p.set_defaults(func=cmd_notify)

    args = parser.parse_args()
    return args.func(args) or 0


if __name__ == "__main__":
    sys.exit(main())
