# Weekly updates

New releases of Ladybird ([ladybird-updates.md](ladybird-updates.md)), pi ([pi-updates.md](pi-updates.md)) and GPUI ([gpui-updates.md](gpui-updates.md)) are taken once a week, in the night from Friday to Saturday, by one agent thread. Chromium is not among them: a new Chrome stable carries security fixes and starts its own update the day it ships ([chromium-updates.md](chromium-updates.md)).

```text
Mac, every 30 min                         Agent thread, one a week, on tech/weekly-<date>
script/weekly_updates.py tick:            Ladybird: move, build, port the layer  ┐ build, test, smoke,
  Saturday, 01:00 or later,               pi: pin, port the chat                 ┘ one Beta with both
  and this week not run yet?  ── yes ──>  GPUI: its own branch, ported and checked,
  what is newer than main?                      then waits for the owner's OK
  start one thread, "started" on Telegram
```

## When it runs

The LaunchAgent asks every 30 minutes; the script does nothing until 01:00 on Saturday, this Mac's time. Then it looks once at the three upstreams and starts one thread for whatever is newer than `main`. With nothing new it starts nothing until the next week.

- The Mac was off that night: the run happens later on Saturday. After Saturday it waits for the next one.
- A look or GPUI's vendoring failed (offline, a release still uploading): the next tick tries again. From 04:00 on, the rest starts without it, and the "started" message names what was left out.
- An update whose agent has not run `done` yet (`hold`) is skipped, and so is a release that was already attempted. The week goes straight to the newest release, past the ones in between.

## The thread

Its first message has a section for each update: the versions, the links, the part of the skill to follow and the command that closes it. Ladybird and pi go first and ship in one Beta (the `engine-update` skill), so a week costs one build number, one run of the checks and one message. GPUI follows on a branch of its own, `tech/gpui-zed-<tag>`: it lands on `main` only after the owner's OK (the `gpui-update` skill), so it must not sit under the Beta's commits. An update that cannot be finished is taken out and closed as `abandoned`; the others go on.

## State and messages

Each update keeps its own state, `done` and `retry` in its script. The weekly run's own state, `~/Library/Application Support/OpenArc-Automation/weekly-update.json`, holds the last night and thread; its log is `~/Library/Logs/OpenArc-Automation/weekly-update.log`. Telegram gets one "started" message with the thread's link, or one that the thread failed to start three times; the agent sends the rest.

## Install

```bash
./script/automation_install.sh install --weekly-only --dry-run   # prints the plist and the commands
./script/automation_install.sh install --weekly-only             # ~/Library/LaunchAgents/com.levochkaa.OpenArc.weekly-update.plist
./script/automation_install.sh status --weekly-only
./script/automation_install.sh uninstall --weekly-only           # state and logs stay
```

`install` also removes the three LaunchAgents the updates had before. The LaunchAgent runs the main checkout's scripts, so land changes to them on `main` first. The Mac needs `t3` with the T3 server running, and `cargo` for GPUI's vendoring.

## By hand

```bash
script/weekly_updates.py status                       # the last run and each update's status
script/weekly_updates.py check --dry-run              # what would start now, with the thread's prompt
script/weekly_updates.py check                        # start it now, whatever the day
script/weekly_updates.py check --only pi              # one update; repeat --only for two
script/weekly_updates.py check --only pi --force      # also when that release was already attempted
```

`python3 script/test_weekly_updates.py` checks the schedule and the thread's prompt without the network or T3.
