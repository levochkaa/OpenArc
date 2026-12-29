# Weekly updates

New releases of Ladybird ([ladybird-updates.md](ladybird-updates.md)), pi ([pi-updates.md](pi-updates.md)) and GPUI ([gpui-updates.md](gpui-updates.md)) are taken once a week, in the night from Friday to Saturday, by one agent thread. Chromium is not among them: a new Chrome stable carries security fixes and starts its own update the day it ships ([chromium-updates.md](chromium-updates.md)).

```text
Mac, every 30 min                         Agent thread, one a week, on tech/weekly-<date>
script/weekly_updates.py tick:
  Saturday, 01:00 or later,               Ladybird: move, build, port the layer  ┐ build, test, smoke,
  and this week not run yet?  ── yes ──>  pi: pin, port the chat                 │ one Beta for the Mac,
  what is newer than main?                GPUI: port the patches and the shell   ┘ Windows and Linux
  start one thread, "started" on Telegram
```

## When it runs

The LaunchAgent asks every 30 minutes; the script does nothing until 01:00 on Saturday, this Mac's time. Then it looks once at the three upstreams and starts one thread for whatever is newer than `main`. With nothing new it starts nothing until the next week.

- The Mac was off that night: the run happens later on Saturday. After Saturday it waits for the next one.
- A look or GPUI's vendoring failed (offline, a release still uploading): the next tick tries again. From 04:00 on, the rest starts without it, and the "started" message names what was left out.
- An update whose agent has not run `done` yet (`hold`) is skipped, and so is a release that was already attempted. The week goes straight to the newest release, past the ones in between.

## The thread

Its first message has a section for each update: the versions, the links, the part of the skill to follow and the command that closes it. All of them share one branch and ship in one Beta for the Mac, Windows and Linux (the `engine-update` skill), so a week costs one build number, one run of the checks and one message. Android is left out: none of the three is in its app, which gets a new build with a new Chromium. GPUI goes last: `ThirdParty/gpui` does not build until its patches are ported (the `gpui-update` skill). The Beta is published without asking the owner. Only Windows waits: its installers go out signed, which needs a SimplySign session on the laptop. The thread opens the sign-in itself, asks the owner only for the code, and adds the installers to the same release once it has it. An update that cannot be finished is taken out and closed as `abandoned`; the others go on.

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
