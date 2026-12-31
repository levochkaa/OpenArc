# Build slots

Several agents work on this Mac at once, each in its own worktree. Seven of them building together left it unusable
(load 513 on 18 cores, under 1 GB of free memory), so heavy work takes turns: `script/build_slot.py` is one queue for
all checkouts.

| What | At once | Who takes it |
| --- | --- | --- |
| Builds and test suites | 2 | `build.sh`, `script/rust_core.sh`, `script/gpui_shell.sh`, `script/android.sh`, `script/quick_tests.py` (one slot for all it compiles here) |
| Runs of `script/mobile_journeys.py` | 1 | The script, while it plays |
| iOS simulators | 2 running, 1 starting | `script/mobile_ui.sh launch ios`, `./build.sh ios-test` with a simulator's `id` |

Nobody has to ask for a slot. A command that waits says so every two minutes and names who works:

```
build_slot: waiting for a build slot
  build-1: pid 58654 since 21:03:28 in issue-37: script/android.sh test
```

Do not kill it or go around it. The wait counts toward the time limit an agent's tool gives a command, so run long ones
in the background.

```sh
script/build_slot.py --status            # who works, who waits, which simulators run
script/build_slot.py -- cargo build      # a slot for a heavy command no script runs
```

- First come, first served. The kernel frees a slot when its holder ends, also when it is killed.
- What a slot's command starts does not wait again. Xcode's own build phases never wait: their build has the slot.
- A command that waits for a simulator holds no build slot, since those who have simulators need builds to finish.
- A simulator of `script/mobile_ui.sh` that nobody touched for 15 minutes is shut down when another one is wanted. Its
  data stays, and `launch` starts it again. Other simulators are counted and left alone.
- After 10 minutes the simulator starts even with too many running, so threads that keep theirs cannot block each other
  for good. `script/mobile_journeys.py` waits for its first one only and plays on fewer when there is no room.
- Work on the build host takes no slot here. The Android builds take one of the host's own (`~/.cache/mac-slot` there).
- `./build.sh run` and `script/android.sh gallery` hold a slot for the build, not while the app is open.

`MAC_SLOT_BUILDS`, `MAC_SLOT_SIMS`, `MAC_SLOT_SIM_IDLE` and `MAC_SLOT_SIM_WAIT` (seconds) change the limits for one
command; `OPENARC_BUILD_SLOT=0` starts it at once. The locks are in `~/Library/Caches/mac-slot`.

Not in the queue: engine builds (`script/ladybird_engine.sh`), release archives and TestFlight uploads.
