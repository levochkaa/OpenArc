# Building: one command, one queue, two machines

Several agents work on this Mac at once, each in its own worktree. Seven of them building together left it unusable
(load 513 on 18 cores, under 1 GB of free memory), so heavy work takes turns: `script/build_slot.py` is one queue for
all checkouts.

`./build.sh` builds everything in the repository: `./build.sh build` and its other actions the Mac and iOS apps,
`./build.sh PART COMMAND` the rest (`./build.sh parts` lists them: android, core, shell, backend, website, ladybird,
chrome, testflight). Each part's own script does the work and takes the slot, so calling it directly is the same.

## The queue

| What | At once | Who takes it |
| --- | --- | --- |
| Builds and test suites | 2 | `build.sh`, `script/rust_core.sh`, `script/gpui_shell.sh`, `script/android.sh`, `script/quick_tests.py` (one slot for all it compiles here), `script/ladybird_engine.sh build`, the archive of `script/ios_testflight.sh`, the app and the deltas of `script/create_sparkle_release.sh`, the server and the site |
| Runs of `script/mobile_journeys.py` | 1 | The script, while it plays |
| iOS simulators | 2 running, 1 starting | `script/mobile_ui.sh launch ios`, `./build.sh ios-test` with a simulator's `id`, `script/run_ios_simulator.sh` (a minute's wait at most: a person looks at it) |

Nobody has to ask for a slot. A command that waits says so every two minutes and names who works:

```
build_slot: waiting for a build slot
  build-1: pid 58654 since 21:03:28 in issue-37: script/android.sh test
```

Do not kill it or go around it. The wait counts toward the time limit an agent's tool gives a command, so run long ones
in the background.

```sh
./build.sh queue                         # who works, who waits, which simulators run
script/build_slot.py -- cargo build      # a slot for a heavy command no script runs
```

- First come, first served. The kernel frees a slot when its holder ends, also when it is killed.
- What a slot's command starts does not wait again. Xcode's own build phases never wait: their build has the slot.
- A command that waits for a simulator holds no build slot, since those who have simulators need builds to finish.
- A simulator of `script/mobile_ui.sh` that nobody touched for 15 minutes is shut down when another one is wanted. Its
  data stays, and `launch` starts it again. One whose checkout is gone is deleted when the next simulator starts. Other
  simulators are counted and left alone.
- After 10 minutes the simulator starts even with too many running, so threads that keep theirs cannot block each other
  for good. `script/mobile_journeys.py` waits for its first one only and plays on fewer when there is no room.
- Work on the build host takes no slot here but one of the host's own (`~/.cache/mac-slot` there).
- Nobody waits for the host while holding a slot here: `./build.sh build` has the Rust core compiled there first
  (`script/rust_core.sh prepare`), then waits for this Mac. When the sources change in between, the core builds here.
- `./build.sh run` and `script/android.sh gallery` hold a slot for the build, not while the app is open.

`MAC_SLOT_BUILDS`, `MAC_SLOT_SIMS`, `MAC_SLOT_SIM_IDLE` and `MAC_SLOT_SIM_WAIT` (seconds) change the limits for one
command; `OPENARC_BUILD_SLOT=0` starts it at once. The locks are in `~/Library/Caches/mac-slot`.

Not in the queue, as they take seconds or wait for a server: signing, notarization, disk images, uploads and apksim.
`script/test_build_slot.py` fails when a script starts a compiler without the queue.

## On the build host

`./build.sh --on wsl …` builds on the Linux build host what can build there, and `--on mac` keeps everything here.

| Part | There | Here | Without `--on` |
| --- | --- | --- | --- |
| `android` build, test, core, app | all of it, OpenArc's Chromium included | the debug signature, the release signature, devices | there, when it answers |
| `ios-build` (Debug) | the core, the app's Swift and the linking | asset catalogs, icons, Info.plist | here |
| `build`, `test`, `local-release` (Mac), `testflight`, `ios-test` | the core, the tools, the shell | Swift and Objective-C++, in Xcode | a Release's core and shell there |
| `core`, `shell` | the builds | their tests | as above |
| `backend` build, test, sync-test; `website` build, test | all of it | | here |
| `chrome` | all of it | | there, always |
| `ladybird` | the Linux and Windows engines (`script/ladybird_linux.sh`, `script/ladybird_windows.sh`) | the Mac's engine | |

The Mac app's Swift stays here: its `@Generable` types need a compiler plugin that Apple ships for macOS only, and its
App Intents metadata comes from Xcode's own tool. Tests need a Mac or a simulator to run in.

- `script/build_host.sh` copies the checkout to a tree of its own there (`~/OpenArcBuilds`, removed after four days
  without use), runs `script/build_part.sh` in it and brings back what was made. No key and no `.env` goes there.
- Killing the command here ends the build there.
- `script/build_host.sh setup` prepares a new host. Swift and Xcode's simulator SDK are set up by the first `ios-build`
  there and again when this Mac's Xcode changes.
- The iOS app from there is for simulators: `script/ios_package.py` writes a Swift package from `project.yml` and the
  open-source Swift of Xcode's version builds it. Use Xcode's build to debug in LLDB and for anything that is released.
- The Rust core made there is used by Xcode's phases while the sources stay as they were (`.build/rust-core/host`).
