#!/usr/bin/env -S python3 -I
"""Keeps the chat's agent on pi's newest release.

Runs on the Mac; see docs/pi-updates.md.

Every week script/weekly_updates.py asks this file for a pi release newer than the one main
pins (Core/openarc-core/src/chat/release.rs) and starts one agent thread for it and the week's
other updates (docs/weekly-updates.md). The commands here:

  status    the current update and the last check (JSON with --json)
  pin       move this checkout to a release: every platform's archive, checksum and size in
            the Rust core and the Mac installer, and the versions in Credits.html
  stage     put a release beside the installed ones, as the app installs it, for live checks
            without the app's own download; older releases stay
  done      the agent finished the update; lets the next one start
  retry     forget an attempt, so the next weekly run starts it again
  notify    send a Telegram message (KODYA_BOT_TOKEN, KODYA_CHAT_ID)

Shares notify and locks with script/chromium_host/chromium_watch.py.
Standard library only; run with python3 -I.
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import re
import shutil
import sys
import tarfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "chromium_host"))
import chromium_watch as common  # noqa: E402 - shares notify, locks and state

REPOSITORY = "earendil-works/pi"
API = f"https://api.github.com/repos/{REPOSITORY}/releases"
RELEASE_URL = f"https://github.com/{REPOSITORY}/releases/tag/v{{version}}"
RELEASE_FILE = "Core/openarc-core/src/chat/release.rs"
INSTALLER_FILE = "Sources/Browser/Chat/BrowserChatAgentInstaller.swift"
CREDITS_FILE = "Sources/Browser/Resources/Credits.html"
# Every archive the app installs: release.rs has all of them, the Mac installer the two Mac ones.
ARCHIVES = (
    "pi-darwin-arm64.tar.gz",
    "pi-darwin-x64.tar.gz",
    "pi-linux-x64.tar.gz",
    "pi-linux-arm64.tar.gz",
    "pi-windows-x64.zip",
    "pi-windows-arm64.zip",
)
MAC_ARCHIVE = "pi-darwin-arm64.tar.gz" if os.uname().machine == "arm64" else "pi-darwin-x64.tar.gz"
RELEASE_TAG = re.compile(r"^v(\d+\.\d+\.\d+)$")


def state_file() -> Path:
    return common.state_dir() / "pi-update.json"


def load_state() -> dict:
    return common.read_json(state_file(), {})


def save_state(state: dict) -> None:
    common.write_json(state_file(), state)


def cache_dir(version: str) -> Path:
    return common.HOME / "Library/Caches/OpenArc-Automation/pi" / version


def agent_root() -> Path:
    """Where the Mac app installs pi (BrowserChatAgentInstaller.defaultRoot), shared by every copy of the app."""
    return common.HOME / "Library/Application Support/OpenArc/ChatAgent"


def github(path: str) -> dict:
    with common.http_get(f"{API}{path}", headers={"Accept": "application/vnd.github+json"}) as response:
        return json.load(response)


def release(tag: str | None = None) -> dict:
    """A published release with every archive the app installs: version, assets (name -> size, sha256)."""
    data = github(f"/tags/{tag}" if tag else "/latest")
    match = RELEASE_TAG.match(data.get("tag_name", ""))
    if not match or data.get("draft") or data.get("prerelease"):
        raise RuntimeError(f"{data.get('tag_name')!r} is not a published release")
    assets = {}
    for asset in data.get("assets") or []:
        digest = asset.get("digest") or ""
        assets[asset["name"]] = {
            "size": asset["size"],
            "sha256": digest.removeprefix("sha256:") if digest.startswith("sha256:") else None,
            "url": asset["browser_download_url"],
        }
    missing = [name for name in ARCHIVES + ("SHA256SUMS",) if name not in assets]
    if missing:
        raise RuntimeError(f"{data['tag_name']} lacks {', '.join(missing)}")
    return {"version": match.group(1), "assets": assets}


def pinned(checkout: Path, ref: str | None = "main") -> str:
    """The release `ref` pins, or the working tree's with no ref."""
    if ref:
        text = common.run(["git", "-C", str(checkout), "show", f"{ref}:{RELEASE_FILE}"]).stdout.decode()
    else:
        text = (checkout / RELEASE_FILE).read_text()
    match = re.search(r'pub const VERSION: &str = "([^"]+)";', text)
    if not match:
        raise RuntimeError(f"no VERSION in {ref or 'the working tree'}:{RELEASE_FILE}")
    return match.group(1)


BRIEF = """\
pi, the chat's agent, {base} -> {version}
- Release notes: {release_url} and the CHANGELOG.md inside the release
- Follow the engine-update skill's pi part (.claude/skills/engine-update/pi.md): pin the release with
  `script/pi_watch.py pin {version}`, read the changes for what the chat uses, port the chat (the extension, the
  launch, the RPC and the files it reads) to every change, and check it with script/chat_agent_check.py and in an
  isolated copy.
- After the Beta: `script/pi_watch.py done --result released --note "{version}"`.
"""


def look(checkout: Path, *, force: bool = False, dry_run: bool = False) -> dict | None:
    """The update to start, if any; logs why not. Raises when GitHub cannot be asked or the release is still
    uploading its archives."""
    version = release()["version"]
    base = pinned(checkout)
    with common.locked("pi-tick", wait=True):
        state = load_state()
        if not dry_run:
            state["last_check"] = common.now()
            state["newest"] = version
            save_state(state)
    if common.version_tuple(version) <= common.version_tuple(base):
        common.log(f"pi up to date: main pins {base}")
        return None
    current = state.get("current") or {}
    if current.get("hold"):
        common.log(f"pi {version}: the update to {current.get('version')} waits for its agent (hold)")
        return None
    attempt = state.get("attempts", {}).get(version)
    if attempt and not force:
        common.log(f"pi {version} was already attempted ({attempt.get('result')}); `retry` allows it again")
        return None
    return {"version": version, "base": base, "label": f"pi {version}", "from": base}


def brief(checkout: Path, update: dict, *, dry_run: bool = False) -> str:
    version = update["version"]
    return BRIEF.format(base=update["base"], version=version, release_url=RELEASE_URL.format(version=version))


def begin(update: dict, thread: dict) -> None:
    """Records the update its thread now owns; it holds newer releases until `done`."""
    with common.locked("pi-tick", wait=True):
        state = load_state()
        state["current"] = {
            "version": update["version"], "base": update["base"], "result": "open", "hold": True,
            "started_at": common.now(), "thread": thread,
        }
        state.setdefault("attempts", {})[update["version"]] = {"started_at": common.now(), "result": "open"}
        save_state(state)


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
    print(f"update      pi {current['base']} -> {current['version']}")
    print(f"result      {current.get('result')}  hold {current.get('hold')}")
    print(f"thread      {thread.get('link') or thread.get('threadId')}")
    if current.get("note"):
        print(f"note        {current['note']}")
    return 0


def download(url: str, sha256: str, path: Path) -> None:
    """Fetches `url` into `path` unless a file with that checksum is there."""
    if path.is_file() and hashlib.sha256(path.read_bytes()).hexdigest() == sha256:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    partial = path.with_suffix(path.suffix + ".part")
    with common.http_get(url, timeout=600) as response, partial.open("wb") as file:
        shutil.copyfileobj(response, file)
    if hashlib.sha256(partial.read_bytes()).hexdigest() != sha256:
        partial.unlink()
        raise RuntimeError(f"{url} does not match its checksum")
    partial.replace(path)


def unpacked(version: str, assets: dict) -> Path:
    """The Mac archive for this Mac, checked and unpacked in the cache: the folder holding `pi/pi`."""
    asset = assets[MAC_ARCHIVE]
    folder = cache_dir(version)
    archive = folder / MAC_ARCHIVE
    download(asset["url"], asset["sha256"], archive)
    target = folder / "unpacked"
    if not (target / "pi/pi").is_file():
        shutil.rmtree(target, ignore_errors=True)
        target.mkdir(parents=True)
        with tarfile.open(archive) as tar:
            tar.extractall(target, filter="tar")
    if not os.access(target / "pi/pi", os.X_OK):
        raise RuntimeError(f"{archive} has no pi/pi program")
    return target


def bun_version(program: Path) -> str | None:
    """The Bun runtime pi is compiled with, as its executable names it."""
    found = collections.Counter(re.findall(rb"bun-v(\d+\.\d+\.\d+)", program.read_bytes()))
    return found.most_common(1)[0][0].decode() if found else None


def checked_assets(target: dict) -> dict:
    """The release's assets, their checksums taken from SHA256SUMS and checked against GitHub's digests."""
    assets = target["assets"]
    sums_asset = assets["SHA256SUMS"]
    with common.http_get(sums_asset["url"]) as response:
        sums = dict(reversed(line.split()) for line in response.read().decode().splitlines() if line.strip())
    for name in ARCHIVES:
        listed = sums.get(name)
        if not listed or (assets[name]["sha256"] and assets[name]["sha256"] != listed):
            raise RuntimeError(f"{name}: SHA256SUMS says {listed}, GitHub says {assets[name]['sha256']}")
        assets[name]["sha256"] = listed
    return assets


def replace(text: str, pattern: str, replacement, name: str, count: int = 1) -> str:
    result, found = re.subn(pattern, replacement, text)
    if found != count:
        raise RuntimeError(f"{name}: expected {count} match(es) of {pattern!r}, found {found}")
    return result


def cmd_pin(args) -> int:
    checkout = Path(args.checkout).resolve() if args.checkout else Path.cwd()
    target = release(f"v{args.version}")
    assets = checked_assets(target)
    old = pinned(checkout, ref=None)
    version = target["version"]

    def size(name: str) -> str:
        return f"{assets[name]['size']:,}".replace(",", "_")

    path = checkout / RELEASE_FILE
    text = replace(path.read_text(), r'pub const VERSION: &str = "[^"]+";', f'pub const VERSION: &str = "{version}";',
                   RELEASE_FILE)
    for name in ARCHIVES:
        text = replace(text, rf'\("{re.escape(name)}",\s*"[0-9a-f]{{64}}",\s*[0-9_]+\)',
                       f'("{name}", "{assets[name]["sha256"]}", {size(name)})', f"{RELEASE_FILE} {name}")
    path.write_text(text)

    path = checkout / INSTALLER_FILE
    text = replace(path.read_text(), r'let version = "[^"]+"', f'let version = "{version}"', INSTALLER_FILE)
    for name in ("pi-darwin-arm64.tar.gz", "pi-darwin-x64.tar.gz"):
        text = replace(text, rf'("{re.escape(name)}",\s*")[0-9a-f]{{64}}(",\s*Int64\()[0-9_]+(\))',
                       lambda m, name=name: f"{m.group(1)}{assets[name]['sha256']}{m.group(2)}{size(name)}{m.group(3)}",
                       f"{INSTALLER_FILE} {name}")
    path.write_text(text)

    path = checkout / CREDITS_FILE
    text = replace(path.read_text(), r"Version: [0-9.]+\. The chat's assistant",
                   f"Version: {version}. The chat's assistant", CREDITS_FILE)
    bun = bun_version(unpacked(version, assets) / "pi/pi")
    old_bun = re.search(r"Version: ([0-9.]+), the runtime pi is built with", text)
    if bun and old_bun and old_bun.group(1) != bun:
        text = replace(text, r"Version: [0-9.]+, the runtime pi is built with",
                       f"Version: {bun}, the runtime pi is built with", CREDITS_FILE)
    path.write_text(text)

    print(f"pinned pi {old} -> {version} in {RELEASE_FILE}, {INSTALLER_FILE} and {CREDITS_FILE}")
    if bun and old_bun and old_bun.group(1) != bun:
        print(f"Bun {old_bun.group(1)} -> {bun}: refresh the Bun section's license text in {CREDITS_FILE} "
              "if Bun's or WebKit's changed")
    else:
        print(f"Bun stays {bun}")
    return 0


def cmd_stage(args) -> int:
    target = release(f"v{args.version}")
    assets = checked_assets(target)
    version = target["version"]
    final = agent_root() / f"pi-{version}"
    if (final / "pi/pi").is_file():
        print(f"pi {version} is already at {final}")
        return 0
    source = unpacked(version, assets)
    staging = agent_root() / f".stage-{version}"
    shutil.rmtree(staging, ignore_errors=True)
    shutil.copytree(source, staging, symlinks=True)
    staging.replace(final)
    print(f"staged pi {version} at {final}; the installed releases stay")
    return 0


def cmd_done(args) -> int:
    with common.locked("pi-tick", wait=True):
        state = load_state()
        current = state.get("current")
        if not current:
            raise SystemExit("error: no update in progress")
        current.update(result=args.result, hold=False, closed_at=common.now())
        if args.note:
            current["note"] = args.note
        state.setdefault("attempts", {}).setdefault(current["version"], {}).update(
            result=args.result, finished_at=common.now())
        save_state(state)
    print(f"pi {current['version']}: {args.result}; the next weekly run may start a newer update")
    return 0


def cmd_retry(args) -> int:
    with common.locked("pi-tick", wait=True):
        state = load_state()
        current = state.get("current") or {}
        version = args.version or current.get("version")
        if not version:
            raise SystemExit("error: no update to retry")
        state.get("attempts", {}).pop(version, None)
        if current.get("version") == version:
            current["hold"] = False
        save_state(state)
    print(f"forgot pi {version}; the next weekly run starts it again, `script/weekly_updates.py check --only pi` now")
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

    p = sub.add_parser("pin", help="move a checkout to a release")
    p.add_argument("version", help="such as 1.10.0")
    p.add_argument("--checkout", help="the checkout to change; the current directory by default")
    p.set_defaults(func=cmd_pin)

    p = sub.add_parser("stage", help="put a release beside the installed ones")
    p.add_argument("version")
    p.set_defaults(func=cmd_stage)

    p = sub.add_parser("done", help="the agent finished; release the hold")
    p.add_argument("--result", choices=("released", "abandoned", "failed"), required=True)
    p.add_argument("--note")
    p.set_defaults(func=cmd_done)

    p = sub.add_parser("retry", help="forget an attempt so the next weekly run starts it again")
    p.add_argument("--version")
    p.set_defaults(func=cmd_retry)

    p = sub.add_parser("notify", help="send a Telegram message")
    p.add_argument("--test", action="store_true", help="label the message as a test")
    p.add_argument("text", nargs="*")
    p.set_defaults(func=cmd_notify)

    args = parser.parse_args()
    return args.func(args) or 0


if __name__ == "__main__":
    sys.exit(main())
