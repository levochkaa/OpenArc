# Ladybird updates

OpenArc's Ladybird engine ([ladybird-engine.md](ladybird-engine.md)) follows Ladybird's releases. Once a week, in the night to Saturday, the Mac looks for a new release and opens one agent thread for it and the week's other updates ([weekly-updates.md](weekly-updates.md)). The agent moves `Ladybird/engine/LADYBIRD_COMMIT` to the release, builds Ladybird on the Mac, ports OpenArc's layer and patches to what changed, verifies the app and publishes a Beta. The stable channel gets the release only after the owner checks the Beta and says OK.

```text
Mac, the night to Saturday                       Agent thread
script/weekly_updates.py tick:                   engine-update skill, Ladybird part:
  newest release tag on GitHub                     pin, fetch, build, port the layer,
  newer than main's LADYBIRD_COMMIT? ── yes ──>    package, app build, test, smoke,
  start the week's thread, "started" on            push main, build the week's Beta, publish,
  Telegram, hold newer releases until `done`       `done`, Telegram
```

Chromium updates work the same way, with the build on the Linux build host ([chromium-updates.md](chromium-updates.md)), and so do updates of the GPUI shell's UI framework ([gpui-updates.md](gpui-updates.md)). The engines' updates hand the agent the `engine-update` skill (`.claude/skills/engine-update/SKILL.md`), which has the steps they share and one part per engine.

## What counts as new

`script/ladybird_watch.py` reads Ladybird's release tags (`<year>.<week>.<n>`, such as `2026.48.1`) with `git ls-remote` and takes the highest. It is new when it is higher than the tag of `main`'s `LADYBIRD_COMMIT`. When `main` pins a commit between releases, the newest release counts unless the build root's clone (`~/ladybird-engine/ladybird`) shows it is already in that commit's history.

Ladybird publishes releases often, several in some weeks; the weekly run takes the newest and skips the ones in between. Each release is attempted once. While an update is open (`hold`), nothing newer starts; `done` or `retry` releases the hold.

## The thread

The weekly thread follows the `engine-update` skill and its Ladybird part (`.claude/skills/engine-update/ladybird.md`). Nothing is built before it starts: the build runs on the Mac, from the thread, in the shared build root `~/ladybird-engine`.

The state, with the current update, its thread and every attempt, is `~/Library/Application Support/OpenArc-Automation/ladybird-update.json`; a lock guards it.

## Messages

Telegram messages go through the same bot as Chromium updates (`KODYA_BOT_TOKEN`, `KODYA_CHAT_ID`). An update sends at most three kinds: "started" (the tick), "finished" (the agent's Beta message with the checks to do by hand) and "blocked" (the agent, or the tick when the thread fails to start three times). `OPENARC_AUTOMATION_NO_NOTIFY=1` turns them off.

## Install

The weekly LaunchAgent starts it: [weekly-updates.md](weekly-updates.md#install).

## By hand

```bash
script/ladybird_watch.py status                       # the current update and the last check
script/weekly_updates.py check --only ladybird        # start it now; --dry-run prints the prompt
script/ladybird_watch.py done --result released --note "2026.48.1"
script/ladybird_watch.py done --result abandoned --note "why"
script/ladybird_watch.py retry                        # allow the last release again, for the next weekly run
script/ladybird_watch.py notify --test                # a message labelled as a test
```
