# pi updates

The chat's agent, pi ([chat.md](chat.md)), follows pi's releases. OpenArc does not build pi: the app pins one release, with each platform's archive, checksum and size, and downloads it when the person installs the assistant. A LaunchAgent on the Mac looks for a new release every 30 minutes and opens an agent thread for it, at most once a week. The agent pins the release, ports the chat to what changed, checks it, and publishes a Beta. The stable channel gets it only after the owner checks the Beta and says OK.

```text
Mac, every 30 min                                Agent thread
script/pi_watch.py tick:                         engine-update skill, pi part:
  newest release on GitHub                         pin, stage, port the chat,
  newer than main's pin? ── yes ──>                chat_agent_check.py, app build, test,
  start one thread, "started" on Telegram,         live chat, push main, build Beta,
  hold newer releases until `done`                 publish, `done`, Telegram, stop
```

It works as the Ladybird update does ([ladybird-updates.md](ladybird-updates.md)), with the same skill (`.claude/skills/engine-update/SKILL.md`) and its pi part (`pi.md`).

## What counts as new

`script/pi_watch.py` reads the latest release of `earendil-works/pi` from GitHub's API: a published release, not a draft or pre-release, tagged `v<major>.<minor>.<patch>`, with every archive the app installs and `SHA256SUMS`. A release still uploading its archives waits for the next tick. It is new when its version is higher than `VERSION` in `main`'s `Core/openarc-core/src/chat/release.rs`.

pi releases several times a week, and each update ends in a Beta, so at most one update starts per week: a newer release waits until 7 days after the last update started (`OPENARC_PI_MIN_DAYS`; `check --force` starts it now). Each release is attempted once. While an update is open (`hold`), the watcher starts nothing newer; `done` or `retry` releases the hold. The next start moves straight to the newest release.

## The thread

The tick starts one T3 thread in this project, in a new worktree on `tech/pi-<version>` from `main`, told to follow the `engine-update` skill and its pi part, and sends the owner the "started" message with its link.

The agent's tools:

- `script/pi_watch.py pin <version>` moves a checkout to a release: `VERSION` and the six archives in `release.rs`, the Mac's two in `BrowserChatAgentRelease.current`, and pi's and Bun's versions in `Credits.html`. Checksums come from the release's `SHA256SUMS`, checked against GitHub's digests.
- `script/pi_watch.py stage <version>` puts the Mac build in `~/Library/Application Support/OpenArc/ChatAgent/pi-<version>` beside the installed releases, as the app installs it, for an isolated copy to run. Downloads are kept in `~/Library/Caches/OpenArc-Automation/pi`.
- `script/chat_agent_check.py` runs a pi release with the worktree's extension against `script/gpui_shell/chat_stub.py`, without the app: an answer, `show_html`, a file read that preserves a leading `@` and a Unicode space, a command that asks for permission and, with Cua Driver installed, a request to list windows.

The state, with the current update, its thread and every attempt, is `~/Library/Application Support/OpenArc-Automation/pi-update.json`; a lock keeps two ticks from starting two threads. The log is `~/Library/Logs/OpenArc-Automation/pi-update.log`.

## Messages

Telegram messages go through the same bot as the engine updates (`KODYA_BOT_TOKEN`, `KODYA_CHAT_ID`): "started" (the tick), "finished" (the agent's Beta message) and "blocked". `OPENARC_AUTOMATION_NO_NOTIFY=1` turns them off.

## Install

```bash
./script/automation_install.sh install --pi-only --dry-run   # prints the plist and the commands
./script/automation_install.sh install --pi-only             # ~/Library/LaunchAgents/com.levochkaa.OpenArc.pi-update.plist
./script/automation_install.sh status --pi-only
./script/automation_install.sh uninstall --pi-only           # state and logs stay
```

The LaunchAgent runs the main checkout's `script/pi_watch.py`, so land changes to it on `main` first. `OPENARC_PI_INTERVAL` sets the interval at install (1800 seconds by default). The Mac needs `t3` with the T3 server running.

## By hand

```bash
script/pi_watch.py status                       # the current update and the last check
script/pi_watch.py check --dry-run              # what would start, with the thread's prompt
script/pi_watch.py done --result released --note "1.11.0"
script/pi_watch.py done --result abandoned --note "why"
script/pi_watch.py retry                        # start the last release again in a new thread
script/pi_watch.py notify --test                # a message labelled as a test
```
