# GPUI updates

The GPUI desktop shell ([gpui-shell.md](gpui-shell.md)) draws with GPUI, Zed's UI framework, vendored in `ThirdParty/gpui` at one commit with OpenArc's patches on top ([its README](../ThirdParty/gpui/README.md)). A LaunchAgent on the Mac looks every six hours for a Zed stable release that builds with a newer GPUI, at most once a week. For one, it vendors that GPUI without the patches, reports which patches still apply, and opens an agent thread. The agent ports the patches and the shell, builds and checks macOS, Windows and Linux, and reports. The update lands on `main` only after the owner's OK, and ships with the next release.

```text
Mac, every 6 h                                        Agent thread
script/gpui_watch.py tick:                            gpui-update skill:
  GPUI commit of Zed's newest stable tag                port the patches (script/gpui_port.py),
  ahead of main's GPUI_COMMIT? ── yes ──>               port the shell, Cargo.lock, credits,
  vendor it without the patches (a commit),             build and test the Mac target, compile
  check the patches against it (the report),            Windows and Linux, live checks,
  start one thread from that commit,                    commit, `done --result ready`,
  "started" on Telegram, hold until `done`              Telegram, wait for the owner's OK
```

Chromium and Ladybird updates work the same way ([chromium-updates.md](chromium-updates.md), [ladybird-updates.md](ladybird-updates.md)), with two differences. They end in a Beta release, since an engine release carries security fixes; a GPUI update carries none, so it stops at a verified branch. And their upstream is a release to build, where GPUI's is source to port 50 patches onto.

## Where GPUI comes from

GPUI has its own repository, `github.com/zed-industries/gpui`, since 9 December 2026; before, its crates lived in Zed's. Zed names the GPUI commit it builds with in its root `Cargo.toml` (`gpui = { git = "…/gpui", rev = "<commit>" }`). `ThirdParty/gpui/GPUI_COMMIT` holds OpenArc's.

## What counts as new

`script/gpui_watch.py` takes Zed's highest stable tag (`v<major>.<minor>.<patch>`, no `-pre`) with `git ls-remote`, reads the `rev` of `gpui` in that tag's `Cargo.toml`, and asks GitHub how it stands to `main`'s `GPUI_COMMIT`. It is new when it is ahead (or diverged). When `main` is already at or past it (an update by hand to a preview's or `main`'s GPUI), nothing starts.

Why Zed's stable tag, not GPUI's `main` or its own tags:

- That commit ran in Zed's Preview channel for a week and ships to everyone who uses Zed, on all three systems. GPUI's `main` gets ten or more commits a day, some of them breaking changes Zed itself has not taken yet.
- GPUI's own version tags (`v0.3.0`) are cut from its `main` on the day, without that week, and are rarer than OpenArc wants to follow.
- One stable release a week bounds the range: 245 commits lie between the GPUI of Zed v1.33.0 and of v1.34.0-pre. GPUI moves fast under the patches: three days of its `main` past this commit fail 18 of the 48 under `patch` (`script/gpui_vendor.sh --check`), so a longer wait costs more than a weekly port.

Each GPUI commit is attempted once. While an update is open (`hold`), the watcher starts nothing newer; `done` or `retry` releases it. A newer release also waits until 7 days after the last update started (`OPENARC_GPUI_MIN_DAYS`; `check --force` starts it now). The next start moves straight to the newest release's GPUI.

## What the watcher prepares

Before the thread starts, in a temporary worktree of `main` under the state directory:

1. `script/gpui_vendor.sh --check` with the new commit: the patches applied in order to the new GPUI, each `applies`, `applies with fuzz` or `FAILS` with the files that rejected it. This is the report in the thread's first message. A patch that fails is left out, so a later one that builds on it may fail for that reason alone.
2. `script/gpui_vendor.sh --pristine`: `ThirdParty/gpui` becomes the new GPUI without the patches, committed as `tech(gpui): vendor gpui <commit> without openarc's patches`. `refs/openarc/gpui-update/<tag>` keeps the commit until `done`.

The thread's worktree, on `tech/gpui-zed-<tag>`, starts from that commit. It does not build: the port is the agent's work. Vendoring takes a few minutes (it fetches GPUI and its dependencies); nothing is compiled.

The state, with the current update, its report, its thread and every attempt, is `~/Library/Application Support/OpenArc-Automation/gpui-update.json`; a lock keeps two ticks from starting two threads. The log is `~/Library/Logs/OpenArc-Automation/gpui-update.log`.

## The port

The `gpui-update` skill (`.claude/skills/gpui-update/SKILL.md`) has the steps. Its tool is `script/gpui_port.py`:

| Command | What it does |
| --- | --- |
| `start DIR` | A scratch git repository in `DIR/port`: the old GPUI with one commit a patch (the patch's name and header as the message), and a branch at the new GPUI. |
| `next DIR` | Cherry-picks the patches onto the new GPUI in order and stops at the first conflict, naming its files. Git merges each patch three ways and follows renamed files, so only real conflicts are left; a patch upstream already holds is dropped and named. |
| `sync DIR` | Copies the port's tree to `ThirdParty/gpui`, to build before the patches are written. |
| `fixup DIR NAME` | Commits a build fix as part of the patch `NAME`. |
| `squash DIR` | Folds the fixups into their patches and puts the patches in name order, the order they apply in. |
| `export DIR` | Writes `ThirdParty/gpui/patches` from the commits. |

`script/gpui_vendor.sh` then rebuilds `ThirdParty/gpui` from the patches, which must give the port's tree.

`python3 script/test_gpui_update.py` checks the watcher, the port tool and the vendor script without the network, with stand-ins for GitHub, `t3`, cargo and GPUI.

## Messages

Telegram messages go through the same bot as the engines' updates (`KODYA_BOT_TOKEN`, `KODYA_CHAT_ID`). An update sends at most three kinds: "started" (the tick, with the thread's link), "ready" (the agent's report, with what to check by hand) and "blocked" (the agent, or the tick when preparing the update or starting the thread fails three times). `OPENARC_AUTOMATION_NO_NOTIFY=1` turns them off.

## Install

```bash
./script/automation_install.sh install --gpui-only --dry-run   # prints the plist and the commands
./script/automation_install.sh install --gpui-only             # ~/Library/LaunchAgents/com.levochkaa.OpenArc.gpui-update.plist
./script/automation_install.sh status --gpui-only
./script/automation_install.sh uninstall --gpui-only           # state and logs stay
```

Without `--gpui-only`, the script installs the Chromium and Ladybird updates' parts too. The LaunchAgent runs the main checkout's `script/gpui_watch.py`, so land changes to it on `main` first. `OPENARC_GPUI_INTERVAL` sets the interval at install (21600 seconds by default). The Mac needs `t3` with the T3 server running, `cargo`, and the network for GitHub; GitHub's compare call needs no token at this rate (`GH_TOKEN` is used when set).

## By hand

```bash
script/gpui_watch.py status                       # the current update, its patch report, the last check
script/gpui_watch.py check --dry-run              # what would start, with the thread's prompt; changes nothing
script/gpui_watch.py done --result ready --note "48 patches, 3 re-expressed"
script/gpui_watch.py done --result landed
script/gpui_watch.py done --result abandoned --note "why"
script/gpui_watch.py retry                        # start the last commit again in a new thread
script/gpui_watch.py notify --test                # a message labelled as a test

GPUI_REV=<commit> script/gpui_vendor.sh --check   # which patches apply to a commit; changes nothing
```

To move to a commit the watcher would not pick (GPUI's `main`, a Zed preview's): branch from `main`, `GPUI_REV=<commit> script/gpui_vendor.sh --pristine`, and follow the skill from its first step.

## Checked on this update

GPUI `ae352876787d` (2026-12-19) built, passed the Mac's checks, and on Windows failed three `person-*` steps
([desktop-compatibility.md](desktop-compatibility.md)) that the build before it passed: two in every run, with one
cause, and one in one run.

- **A window's bounds.** This GPUI reports and takes the visible frame as a window's bounds on Windows, title bar
  and border included; the one before used the client area, as X11 does. The shell places every pop-up at its
  window's origin plus a point of its content, so with a system title bar each stood a title bar (45 px at 150 %)
  higher. The site control center lay over its own button: the second press went to the popover's window, so
  `person-site-controls-button-closes` failed, and `person-hover` after it behind the popover. The browser window
  also opened a title bar shorter than its session saved it (2058×1299 for 2062×1346), and a pop-up's content lost
  its border's width on three sides. Patch `0051-windows-content-bounds` makes `bounds()`, `window_bounds()`, the
  bounds a window opens with and `set_bounds` the content's again. With it the row menu of the scenario's captures
  stands at the pixels it had on the build before, and the command bar and the link status where they stood.
- **`person-toolbar-address-opens`** failed once, in the one run made before patch `0050`. It passed in the eight
  runs since, also on a build without `0051`, in the order of steps of the run that failed, and by hand with
  another process's window holding the front. Not reproduced; nothing changed for it.

What found the cause: the window that took the press (a log of each window's rectangle and client origin at the
mouse messages), not the order of activation and mouse events, which was as before.

| Platform | Person steps | Whole scenario | Notes |
| --- | --- | --- | --- |
| Windows 11 x86_64 | 32 of 32 | 356 of 360, clean exit | `ladybird-ime-composing` and `-committed` need the Korean input method, which the laptop lacks. `find-matches` and `ladybird-context-menu` failed in the long run and passed alone; the second also after the steps before it, twice, and in the Ladybird steps run together |
| Ubuntu 22.04 x86_64 on WSL2, Xvfb | 28 of 28 | 347 of 347 | Captures within 0.9 % of the build before's |

Looked at on the screen (`screen-shot`): the command bar clear around its panel with its own shadow, the site
control center under its button, Reload's tooltip under it, the address row's menu at the pointer. Not looked at:
drags of links and files out of the window and the taskbar icon, beyond what the scenario's steps check.
