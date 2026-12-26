# pi updates

The chat's agent, pi ([chat.md](chat.md)), follows pi's releases. OpenArc does not build pi: the app pins one release, with each platform's archive, checksum and size, and downloads it when the person installs the assistant. Once a week, in the night to Saturday, the Mac looks for a new release and opens one agent thread for it and the week's other updates ([weekly-updates.md](weekly-updates.md)). The agent pins the release, ports the chat to what changed, checks it, and publishes a Beta. The stable channel gets it only after the owner checks the Beta and says OK.

```text
Mac, the night to Saturday                       Agent thread
script/weekly_updates.py tick:                   engine-update skill, pi part:
  newest release on GitHub                         pin, stage, port the chat,
  newer than main's pin? ── yes ──>                chat_agent_check.py, app build, test,
  start the week's thread, "started" on            live chat, push main, build the week's Beta,
  Telegram, hold newer releases until `done`       publish, `done`, Telegram
```

It works as the Ladybird update does ([ladybird-updates.md](ladybird-updates.md)), with the same skill (`.claude/skills/engine-update/SKILL.md`) and its pi part (`pi.md`).

## What counts as new

`script/pi_watch.py` reads the latest release of `earendil-works/pi` from GitHub's API: a published release, not a draft or pre-release, tagged `v<major>.<minor>.<patch>`, with every archive the app installs and `SHA256SUMS`. A release still uploading its archives is tried again half an hour later. It is new when its version is higher than `VERSION` in `main`'s `Core/openarc-core/src/chat/release.rs`.

pi releases several times a week; the weekly run takes the newest. Each release is attempted once. While an update is open (`hold`), nothing newer starts; `done` or `retry` releases the hold.

## The thread

The weekly thread follows the `engine-update` skill and its pi part.

The agent's tools:

- `script/pi_watch.py pin <version>` moves a checkout to a release: `VERSION` and the six archives in `release.rs`, the Mac's two in `BrowserChatAgentRelease.current`, and pi's and Bun's versions in `Credits.html`. Checksums come from the release's `SHA256SUMS`, checked against GitHub's digests.
- `script/pi_watch.py stage <version>` puts the Mac build in `~/Library/Application Support/OpenArc/ChatAgent/pi-<version>` beside the installed releases, as the app installs it, for an isolated copy to run. Downloads are kept in `~/Library/Caches/OpenArc-Automation/pi`.
- `script/chat_agent_check.py` runs a pi release with the worktree's extension against `script/gpui_shell/chat_stub.py`, without the app: an answer, `show_html`, a file read that preserves a leading `@` and a Unicode space, a command that asks for permission and, with Cua Driver installed, a request to list windows.

The state, with the current update, its thread and every attempt, is `~/Library/Application Support/OpenArc-Automation/pi-update.json`; a lock guards it.

## Messages

Telegram messages go through the same bot as the engine updates (`KODYA_BOT_TOKEN`, `KODYA_CHAT_ID`): "started" (the tick), "finished" (the agent's Beta message) and "blocked". `OPENARC_AUTOMATION_NO_NOTIFY=1` turns them off.

## Install

The weekly LaunchAgent starts it: [weekly-updates.md](weekly-updates.md#install).

## By hand

```bash
script/pi_watch.py status                       # the current update and the last check
script/weekly_updates.py check --only pi        # start it now; --dry-run prints the prompt
script/pi_watch.py done --result released --note "1.11.0"
script/pi_watch.py done --result abandoned --note "why"
script/pi_watch.py retry                        # allow the last release again, for the next weekly run
script/pi_watch.py notify --test                # a message labelled as a test
```
