# Chromium updates

OpenArc follows Chrome's stable channel the day it ships. Ladybird releases go through the same kind of automation, on
the Mac ([ladybird-updates.md](ladybird-updates.md)), and so does the GPUI shell's UI framework
([gpui-updates.md](gpui-updates.md)). A watcher on the Linux build host starts the Chrome engine's
update as soon as Chrome publishes a newer stable, and the Mac opens an agent thread for it right away. The agent
resolves the conflicts while the host syncs and builds every target, fixes the pipeline when it fails, then adapts
OpenArc, verifies it and publishes a Beta. The stable channel gets the release only after the owner checks the Beta
and says OK.

```text
Linux build host, every 30 min              Mac, every 5 min                     Agent thread
check: newer stable?  ── yes ──> pipeline   mac-tick: push main's engine,        engine-update skill:
  (Chrome's VersionHistory,      resolve      read host status ── started ──>    resolve conflicts during the build,
   mac, linux, win, win_arm64)   merge        start one thread per version,      fix failures, retry, rebuild,
                                 fetch        send it the milestones:            pull, build, test, smoke,
                                 build mac,     conflicts, failed, built         push main, build Beta, publish, `done`, Telegram, stop
                                 linux, win, ── status.json
                                 win-arm64, android
```

## What counts as new

`script/chromium_host/chromium_watch.py check` asks Chrome's VersionHistory API
(`https://versionhistory.googleapis.com/v1/chrome/platforms/<mac|linux|win64>/channels/stable/versions`) for each
platform's newest stable and takes the newest of the three. Chrome for
Android has tags of its own in between; the Android engine takes the desktop's. It is new when it is newer than the engine's
`Chromium/VERSION` on `main` (pushed to the host by the Mac) and Chromium's repository already has its tag. One tag
builds every target, so a release that reached one platform first is built for all. `status` shows each
platform's stable.

Each version is attempted once; the agent starts it again with `retry` and `check`. While an update waits for its
agent (`hold`: built, conflicts or failed), the watcher starts nothing newer and logs that a newer version waits.
`done` or `retry` releases the hold.

## The pipeline on the host

`check` starts `chromium_watch.py run` in the tmux session `openarc-chromium-update`; `script/chrome_engine.sh`
refuses to start a step while it runs, and the watcher starts nothing while one of `chrome_engine.sh`'s sessions
runs. The log is `~/chrome-engine/logs/update-<version>.log` (`logs/latest-update.log` links the last one).

| Phase | What happens |
| --- | --- |
| `resolve` | The old and the new tag in the engine checkout's repository (a shallow fetch of the tag's objects when the checkout lacks it; the working tree stays as it is). |
| `merge` | Each override in `Chromium/chromium_src` three ways with `git merge-file --diff3`: the file at the old tag, OpenArc's override, the file at the new tag. `merged/` is the new `Chromium/chromium_src`, conflicts with markers; `build/` holds what merged cleanly. Each patch of `Chromium/engine/patches` replayed on the new tag in series order (per target, since a patch may be for some targets only): its files at the old tag before and after it, merged onto the new tag's files after the patches before it, then diffed again. `patches/` is the new patch set; a patch that conflicts keeps its old text there and `patch-conflicts/<patch>/` holds its files with markers. The Android app's patches, `Chromium/engine/android/patches`, go the same way to `android-patches/` and `android-patch-conflicts/`. |
| `fetch-mac`, `fetch-linux`, `fetch-android` | `engine_build.sh fetch` at the new tag for the Mac checkout, the Linux checkout, which Windows shares, and the Android checkout. `out/` is kept, so the builds are incremental where they can be. |
| `prepare-`, `build-`, `package-<target>` | `engine_build.sh` for mac, mac-x64, linux, win, win-arm64 and android with `build/` and `patches/` (Android: `android-patches/`, no overrides). A conflicting override is left out, so the build keeps the upstream file and finishes; a conflicting patch stops here, since the layer needs its patches. |

The merge runs before the fetch, so the agent gets the conflicts within minutes while the checkouts sync.

The status file is `~/.local/state/openarc-engine-update/status.json` on the host: the version, `base`, each
platform's stable, `phase`, `result` (`running`, `built`, `conflicts`, `failed`, then `released` or `abandoned`),
`conflicts` (override paths, `patches/<name>` and `android-patches/<name>`), the state of every override (`merge`) and patch (`patches`),
timings per phase, the log, the work directory and each target's `dists`. The work directory (`updates/<version>/`
next to it) keeps `base/`, `theirs/`, `merged/`, `build/`, `patches/`, `patch-conflicts/` and `merge.json`.

## The Mac side

The LaunchAgent runs `chromium_watch.py mac-tick` from the main checkout:

1. When the host is idle, pushes `main`'s committed `Chromium/`, `script/chromium_host` and the headers
   `Chromium/engine/apply.sh` copies to `~/chrome-engine/openarc/main/repo` on the host, at their repository paths.
   The watcher and its timer run from that copy, so uncommitted work never reaches an automatic build. Manual
   `chrome_engine.sh` steps use each target root's `openarc/repo`.
2. Reads the host's status over ssh.
3. For an update it has no thread for (running, built, conflicts or failed), starts one T3 thread in this project, in
   a new worktree on `tech/chromium-<version>` from `main`, told to follow the `engine-update` skill and its Chromium
   part (`.claude/skills/engine-update/chromium.md`), and sends the owner the "started" message with its link.
4. For an update that has a thread, sends it each milestone of the host's current run once: the conflicts the
   merge left, a failure (phase and error), the end of the build. A working agent reads the message in its running
   turn, through `~/.local/bin/t3-steer`; without that tool `t3 thread send` queues it as the next turn. A finished
   thread wakes up. A retried run reports its milestones again.

Its state, with each update's thread and the milestones sent, is
`~/Library/Application Support/OpenArc-Automation/engine-update.json`; a lock keeps two ticks from starting two
threads. Its log is `~/Library/Logs/OpenArc-Automation/chromium-update.log`.

## Messages

Telegram messages go through the bot in `KODYA_BOT_TOKEN` to `KODYA_CHAT_ID`, read from the environment or `~/.env`
on each machine and never printed. An update sends at most three kinds: "started" with the agent thread's link (the
Mac, when the thread starts), "finished" (the agent's Beta message with the checks it played), and "blocked" (the
agent, when only the owner can go on, or the Mac, when the thread fails to start three times). Failures and conflicts
go to the agent thread, not to Telegram. `OPENARC_AUTOMATION_NO_NOTIFY=1` turns them off.

## Install

Land the automation on `main` first: the LaunchAgent runs the main checkout, and the host runs `main`'s copy.

```bash
./script/automation_install.sh install --chromium-only --dry-run   # prints the plist, the units and the commands
./script/automation_install.sh install --chromium-only             # LaunchAgent + host timer
./script/automation_install.sh status --chromium-only
./script/automation_install.sh uninstall --chromium-only           # state and logs stay
```

Without `--chromium-only` the script also installs the weekly updates' LaunchAgent ([weekly-updates.md](weekly-updates.md)). `install` pushes `main` to the
host, writes `~/.config/systemd/user/openarc-chromium-watch.{service,timer}` there and enables the timer, and loads
`~/Library/LaunchAgents/com.levochkaa.OpenArc.chromium-update.plist`; both replace the CEF build's watcher of the
same names. The host needs lingering (`loginctl enable-linger`) so the timer runs without a login. The Mac needs `t3`
with the T3 server running, and ssh to the host without a prompt.

## By hand

```bash
script/chromium_watch.sh status                       # on the host, over ssh
script/chromium_watch.sh check --dry-run              # what would start, then the resolve and merge phases
script/chromium_watch.sh check --dry-run --baseline 158.0.8127.89 --target 158.0.8127.108
script/chromium_watch.sh merge --base 160.0.8195.19 --new 160.0.8195.45 --out /tmp/merge
script/chromium_watch.sh retry                        # build the last version again
script/chromium_watch.sh done --result abandoned --note "why"
script/chromium_watch.sh notify --test                # a message labelled as a test
```

`check --dry-run` changes no state and no checkout: it stops after the merge, in a scratch work directory it prints.
Its `resolve` phase may fetch a tag's objects into `refs/openarc/base` or `refs/openarc/next` of an engine checkout.

`OPENARC_BUILD_HOST` (default `wsl`) picks the host and `OPENARC_ENGINE_UPDATE_ROOT` (default `~/chrome-engine`) the
root that holds main's copy and the logs; `OPENARC_ENGINE_ROOT_<MAC|MAC_X64|LINUX|WIN|WIN_ARM64|ANDROID>` move a target's root,
`OPENARC_ENGINE_TARGETS` (default `mac mac-x64 linux win win-arm64 android`; `mac-x64` is the Mac framework's x86_64 build, which `pull` merges into the universal framework) limits the targets, `OPENARC_ENGINE_NINJA_JOBS` caps the build's
jobs. `OPENARC_AUTOMATION_STATE_DIR` moves the state directory, `OPENARC_AUTOMATION_INTERVAL` sets the Mac's interval
at install.
