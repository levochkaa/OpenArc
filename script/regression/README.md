# Regression journeys

`journeys.json` is the regression plan: one journey for each user-visible behaviour that was once reported broken. A
journey says what a person does, with a pointer, a keyboard or a finger, and what must be seen afterwards. It is
played on every platform it names. [docs/regression-journeys.md](../../docs/regression-journeys.md) has the purpose,
the coverage tables and the order of automation.

## Validate

```sh
script/regression/validate.py                    # the plan parses, ids are unique, every named check exists
script/regression/validate.py CATALOGUE.jsonl    # also: every report of the catalogue is in exactly one journey
script/regression/validate.py --markdown         # the tables of docs/regression-journeys.md, to paste there
```

Exit status 0 when the plan holds, 1 with the list of problems. Python's standard library only. The catalogue of
reports is kept outside the repository (one JSON object a line: `id`, `status`, `date`, `refs` with dates); without
it the validator checks the source ids for duplicates only. Run the validator after every change to the plan and
after renaming or removing a check step or a test file: a name the plan cites and the repository no longer has fails
it.

## A journey

| Field | Meaning |
| --- | --- |
| `id` | Stable, kebab-case, starts with the area: `toolbar-copy-url-button-copies-and-releases`. |
| `area` | `window`, `tabs`, `pointer`, `menus`, `toolbar`, `commandbar`, `shortcuts`, `split`, `settings`, `onboarding`, `defaultbrowser`, `updates`, `sync`, `downloads`, `extensions`, `media`, `pages`, `chat`, `agents`, `other`, `l10n`, `perf`, `crash`, `ios`, `web`. |
| `title` | The behaviour, stated positively, on one line. |
| `platforms` | Where it is played: `macos-gpui` (the Mac app), `windows`, `linux`, `ios`, `ipados`, `android`, `web`. Where the behaviour exists, not where it was reported. |
| `priority` | `p0`: what a person meets in the first five minutes (tabs, sidebar, toolbar buttons, command bar, Settings, shortcuts, menus, hover, window drag, updates, sign-in, default browser, import, the welcome, launch and quit). `p1`: common features. `p2`: rare paths and polish. |
| `preconditions` | The state to start from. |
| `steps` | `{do, target, detail}`, what a person does. `do` is `click`, `right-click`, `double-click`, `hover`, `move-away`, `drag`, `key`, `type`, `scroll`, `launch`, `relaunch`, `resize`, `wait` or `command` (something outside the window: a CLI call, an installer, a system setting); for touch also `tap`, `long-press`, `swipe`, `pinch`, `rotate`. `target` names the control by its label and place, with its accessibility identifier in backticks where it has one. |
| `expect` | Results a script can observe: a field of the shell's control-file `state`, a frame, a pixel fact of the screen as composed, a file or a process. |
| `needs` | What a check must have to catch the defect: `real-pointer`, `real-keyboard`, `screenshot`, `geometry`, `unit`, `device`, `network`, `installer`, `two-launches`. Empty: control-file input and a state read are enough. |
| `why_synthetic_input_misses_it` | With `real-pointer` or `real-keyboard`: why a posted event or a direct handler call passes while the defect is there. |
| `sources` | Ids of the reports the journey covers. They point into the catalogue and are opaque here. |
| `reported_dates` | The number of distinct dates on which those reports came. |
| `automated_by` | Platform → existing checks that play the journey with the kind of input it needs and assert its result. |
| `exercised_by` | Optional. Platform → checks that touch the behaviour with synthetic input, or without the assertion that would catch the defect. |
| `status` | Platform → `covered` (a check in `automated_by` asserts it), `partly` (only `exercised_by`, or `automated_by` asserts part of `expect`), `uncovered`. |
| `note` | Optional. `declined by the owner` marks a behaviour that was asked for and then left as it is (always `p2`); otherwise a fact a tester needs. |

The top level also has `not_testable`: `{id, reason}` for reports that describe no behaviour to test.

## From a journey to a check

A check is named as the plan's `automated_by` and `exercised_by` name it:

| Name | Where |
| --- | --- |
| `checks.py:<step>` | a step of the shared Windows and Linux scenario, `script/gpui_shell/checks.py` |
| `parity.py:<step>` | a step of the Mac scenario, `script/gpui_shell/parity.py` |
| `smoke_test.py:<check>` | a check of the engine smoke test, `script/smoke_test.py` |
| `script/regression/journeys/<journey id>.ui` | the journey as `openarc ui run` commands, played by `script/ui_journeys.py` |
| a path | a file of tests or a live script: `Tests/OpenArcTests/<File>.swift`, `Desktop/openarc-shell/src/<file>.rs`, `Backend/tests/<file>.ts` |

The convention for new steps:

1. A step written to play journey `X` is named `j-X`. A journey that takes several steps names them
   `j-X--<part>`: `j-toolbar-copy-url-button-copies-and-releases--copied`, `…--released`. The same name is used in
   every script that has steps, so `windows_check.py j-X` and `parity.py run j-X` play the same journey.
2. The step plays the journey's `steps` with the input its `needs` name: the system's pointer for `real-pointer`
   (`person_click`, `person_move`, `person_drag` in `checks.py`; a `pointer` step in `parity.py`), real keys for
   `real-keyboard` (`page_shortcut`), and asserts every line of `expect` it can. A press through the control file or
   an accessibility press does not count for a `real-pointer` journey: such a step goes to `exercised_by`.
3. The change that adds the step adds its name to the journey's `automated_by` for each platform the script plays
   on, and moves that platform's `status` to `covered`, or to `partly` while lines of `expect` stay unasserted.
4. A new step goes into its scene, with the areas it belongs to: `script/gpui_shell/scenes.py` for `parity.py`,
   `desktop_scenes.py` for `checks.py`. That is how a short run finds the steps it needs.
5. A test in a file (Swift Testing, a Rust `#[test]`) keeps its own name; the plan lists the file's path.

## A journey as a `.ui` file

`script/regression/journeys/<journey id>.ui` plays the journey in OpenArc's own interface, one `openarc ui` command a
line ([agent-access.md](../../docs/agent-access.md)). `script/ui_journeys.py` starts a background copy of the Debug
build on a virtual display of its own and plays every file it can in about 17 minutes; `--only <journey id>` plays one,
and `--socket` with `--cli` plays them in a copy that already runs, on any system. `--windowless` plays them in memory
in seconds, without an app or an engine: run it after every edit of the shell, and write a new file against it, then
play it once in the copy ([what it does not see](../../docs/regression-journeys.md#playing-the-journeys-today)).
`--pointer` (Mac, with cua-driver) sends the presses and drags as the system's own events into the copy's window in the
background: it catches a page's window over a control, which an `openarc ui` click passes. The person's pointer does not
move. A press right after `hover` stays the app's own, and a journey that needs `real-pointer` is still not covered by
it: nothing hovers or comes to the front.
The scenarios (`parity.py`, `linux_check.py`, `windows_check.py`) play every file without a marker or a `relaunch` too, as the steps `j-<journey id>`.

`script/regression/journeys/mobile/<journey id>.ui` does the same in the iOS and Android apps, with the commands of
`script/mobile_ui.sh` ([mobile-ui-checks.md](../../docs/mobile-ui-checks.md)); `script/mobile_journeys.py` plays them.

```
openarc open {site}/red.html
click browser.sidebar.new-tab
expect browser.command.query --state focused
! click browser.settings.agent-access
```

`{site}` is the server of the fixture pages (`script/gpui_shell/parity/pages`) and `{host}` the same without the
scheme. A line that starts with `!` passes when OpenArc refuses it; `relaunch` quits OpenArc and starts it again on
the same data. The first lines may hold markers:

| Marker | Start |
| --- | --- |
| `as-person` | Presses what is kept for the person and sees private windows. |
| `welcome` | As for someone new. |
| `browsers` | With the made-up browsers of `browsers.py` to import from. |
| `fresh` | A copy of its own, with nothing another journey left: a second window, a changed setting, a tip already shown. |
| `in-memory` | Only with `--windowless`: the chat's made-up assistant, what the engine or macOS draws or asks in a copy, a page in full screen, or a new window in front of the others, which a background copy opens behind them. |
| `updated` | Only with `--windowless`: as after an update. |
| `web-app` | Only with `--windowless`: the installed app of the red page instead of the browser. |
| `on macos-gpui windows` | Only on these systems. |

Further down, `on windows linux: press Alt+Shift+=` is a command of those systems alone. `coverage` fails when something in sight takes a
click and has no role or name; every file ends with one. Name controls by id, or by the English title where they have
none, and wait for what shows (`wait`, `expect`), never for a time.

Write a new check of a menu, a dialog, a pane or a field as such a file. The clicks and keys are given inside the app,
so a journey that needs `real-pointer` or `real-keyboard` lists its file in `exercised_by`: the file shows that the
interface does the right thing with a click, the pointer step that a real click arrives.

`validate.py` holds both ends: a `j-…` step whose journey is not in the plan fails it, a `j-X` step the journey `X`
does not list fails it, and so does a listed name that no longer exists. A `.ui` file is held the same way. Steps written before the convention (the
`person-…` steps, the Mac pointer steps) keep their names and are listed the same way.

## Changing the plan

- A new report: find the journey that tests the same thing on the same surface and add the report's id to its
  `sources`; write a new journey only when the tester would do or look at something different.
- Keep the wording to what OpenArc does and shows. State values as plain numbers.
- Keep ids stable: check steps and reports of runs carry them.
