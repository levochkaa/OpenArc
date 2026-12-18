# Ladybird updates

OpenArc's Ladybird engine ([ladybird-engine.md](ladybird-engine.md)) follows Ladybird's releases. A LaunchAgent on the Mac looks for a new release every 30 minutes and opens an agent thread for it, at most once a week. The agent moves `Ladybird/engine/LADYBIRD_COMMIT` to the release, builds Ladybird on the Mac, ports OpenArc's layer and patches to what changed, verifies the app and publishes a Beta. The stable channel gets the release only after the owner checks the Beta and says OK.

```text
Mac, every 30 min                                Agent thread
script/ladybird_watch.py tick:                   engine-update skill, Ladybird part:
  newest release tag on GitHub                     pin, fetch, build, port the layer,
  newer than main's LADYBIRD_COMMIT? ── yes ──>    package, app build, test, smoke,
  start one thread, "started" on Telegram,         push main, build Beta, publish, `done`, Telegram, stop
  hold newer releases until `done`
```

Chromium updates work the same way, with the build on the Linux build host ([chromium-updates.md](chromium-updates.md)), and so do updates of the GPUI shell's UI framework ([gpui-updates.md](gpui-updates.md)). The engines' updates hand the agent the `engine-update` skill (`.claude/skills/engine-update/SKILL.md`), which has the steps they share and one part per engine.

## What counts as new

`script/ladybird_watch.py` reads Ladybird's release tags (`<year>.<week>.<n>`, such as `2026.48.1`) with `git ls-remote` and takes the highest. It is new when it is higher than the tag of `main`'s `LADYBIRD_COMMIT`. When `main` pins a commit between releases, the newest release counts unless the build root's clone (`~/ladybird-engine/ladybird`) shows it is already in that commit's history.

Ladybird publishes releases often, several in some weeks, and each update ends in a Beta, so at most one update starts per week: a newer release waits until 7 days after the last update started (`OPENARC_LADYBIRD_MIN_DAYS`, `check --force` starts it now). Each release is attempted once. While an update is open (`hold`), the watcher starts nothing newer and logs that a newer release waits; `done` or `retry` releases the hold. The next start moves straight to the newest release, skipping the ones in between.

## The thread

The tick starts one T3 thread in this project, in a new worktree on `tech/ladybird-<tag>` from `main`, told to follow the `engine-update` skill and its Ladybird part (`.claude/skills/engine-update/ladybird.md`), and sends the owner the "started" message with its link. Nothing is built before the thread starts: the build runs on the Mac, from the thread, in the shared build root `~/ladybird-engine`.

The state, with the current update, its thread and every attempt, is `~/Library/Application Support/OpenArc-Automation/ladybird-update.json`; a lock keeps two ticks from starting two threads. The log is `~/Library/Logs/OpenArc-Automation/ladybird-update.log`.

## Messages

Telegram messages go through the same bot as Chromium updates (`KODYA_BOT_TOKEN`, `KODYA_CHAT_ID`). An update sends at most three kinds: "started" (the tick), "finished" (the agent's Beta message with the checks to do by hand) and "blocked" (the agent, or the tick when the thread fails to start three times). `OPENARC_AUTOMATION_NO_NOTIFY=1` turns them off.

## Install

```bash
./script/automation_install.sh install --ladybird-only --dry-run   # prints the plist and the commands
./script/automation_install.sh install --ladybird-only             # ~/Library/LaunchAgents/com.levochkaa.OpenArc.ladybird-update.plist
./script/automation_install.sh status --ladybird-only
./script/automation_install.sh uninstall --ladybird-only           # state and logs stay
```

Without `--ladybird-only`, the script installs the Chromium update's parts too. The LaunchAgent runs the main checkout's `script/ladybird_watch.py`, so land changes to it on `main` first. `OPENARC_LADYBIRD_INTERVAL` sets the interval at install (1800 seconds by default). The Mac needs `t3` with the T3 server running.

## By hand

```bash
script/ladybird_watch.py status                       # the current update and the last check
script/ladybird_watch.py check --dry-run              # what would start, with the thread's prompt
script/ladybird_watch.py done --result released --note "2026.48.1"
script/ladybird_watch.py done --result abandoned --note "why"
script/ladybird_watch.py retry                        # start the last release again in a new thread
script/ladybird_watch.py notify --test                # a message labelled as a test
```
