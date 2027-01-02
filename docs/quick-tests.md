# Quick tests

`script/quick_tests.py` runs every test that needs no app, no screen and no simulator, on all systems at once:

```sh
script/quick_tests.py                       # everything
script/quick_tests.py --changed             # what this branch and the working tree can break
script/quick_tests.py windows linux         # two lanes
script/quick_tests.py windows:journeys --only tabs-   # one part, some of its tests
script/quick_tests.py walks --walks 600              # a long random check
```

| Lane | What runs | Where |
| --- | --- | --- |
| `mac` | The core's and the shell's Rust tests, the regression journeys in memory | This Mac |
| `linux` | The same three | The build host |
| `windows` | The same three | Built on the build host, run on the Windows laptop, on no screen |
| `walks` | Random walks through the shell's interface | The build host |
| `android` | The app's unit tests on the JVM | The build host ([android-app.md](android-app.md#building-and-checking)) |
| `server`, `website`, `scripts` | Their own tests, and the regression plan | This Mac |

After an edit the desktop's three systems, about 6,000 tests, take about a minute; the first run after the shared tree
was removed takes six. A failure prints the test's name and reason and the path of its log. `--changed` picks lanes by
path (`CHANGED` in the script). What compiles on this Mac waits for one [build slot](build-slots.md).

Not in it, because they need Xcode or a simulator: the Swift tests of the Mac app (`./build.sh test`, half a minute),
of the iOS app (`./build.sh ios-test`) and the phone and tablet journeys (`script/mobile_journeys.py`).

## Linux and Windows

Both build in one tree on the build host, `/Users/lev/OpenArcTests/tree`, which every checkout shares, so a new worktree
starts warm. One run at a time has it, until its Linux and Windows parts are done; the next says that it waits. The laptop gets the test programs and the files they
read at the same path of its C: drive: the paths compiled into the tests hold there too.

On Windows nothing opens a window or takes the pointer, so a run disturbs nobody at the laptop, unlike
`windows_check.py`, which plays the scenario in the real app. A test gets an empty home and no key or token.

A test that assumes one system fails here first. Compare paths as paths, close a database before its folder is removed,
and ask for a width or a key by `cfg!(target_os)`.

## Random walks

A walk leaves from where a journey ends and takes 200 steps: it presses, drags, types into fields and runs commands,
picked by its number from what shows. It fails when the shell panics or hangs, when a tab has two rows or a Space is
not selected, when a control has no name, or when Escape leaves a menu open. The code is
`Desktop/openarc-shell/src/ui_check/wander.rs`; `LEFT_ALONE` names what a walk does not press.

A run takes 48 walks. The first 24 are the same each time, so a failure there comes from the edit. The other 24 get new
numbers in each run and look for faults nobody has met: such a failure may be older than the edit, and the next run will
not repeat it. Fix it all the same. `--seed NUMBER` takes the walks from that number on, none of them new.

The log names the new numbers, the journey a failed walk left from and the file on the build host with its steps, one
`openarc ui` command a line. Play it again with `script/quick_tests.py walks --walks 1 --seed NUMBER`, find the steps
that matter and write them as a journey. Tab ids are new in each run, so a rare failure may need a few tries.

Walks run on Linux only: there a random press reaches no person's Finder, settings or browser.
