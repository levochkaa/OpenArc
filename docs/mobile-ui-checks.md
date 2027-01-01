# Checking the iOS and Android apps

`script/mobile_ui.sh` lets an agent or a script use the phone and tablet apps as a person does: it reads the controls in
sight, puts fingers on them and tells what changed. It is what `openarc ui` is for the desktop app
([agent-access.md](agent-access.md#openarcs-own-interface)), with the same words, refs and answers. Nothing comes to the
front, and no person's simulator or emulator is touched: every checkout has its own.

```sh
script/mobile_ui.sh launch ios --build --fresh       # or android; --device "iPad Pro 11-inch (M5)" --os 26.5, --device tablet
script/mobile_ui.sh snapshot -i
script/mobile_ui.sh click browser.newTab
script/mobile_ui.sh screenshot
script/mobile_ui.sh stop --delete
```

`--help` lists every command. After an edit, `launch … --build` builds the app and starts it again in seconds; without
`--fresh` it keeps its data; `--fresh` also empties that simulator's Keychain, where the account and settings outlive the app. With both apps running, name one before the command: `--on ios`.

## Reading and touching

```
[8] click browser.showTabs
+ button "Mobile Page" [ref=u21]
+ button "Spaces" [ref=u4]
- button "Page Menu" [ref=u17]
```

- A target is a ref (`@u21`), an id (`browser.settings.done`, the same in every language and on both systems), or a role
  and a name (`button "New Tab"`). `snapshot --ids` prints the ids.
- A touch waits until the interface is still, scrolls to the control, and is refused with the reason when a finger cannot
  reach it: `button "Close" (@u36) is covered by "Close".` So a click that passes says a person could do it.
- After a touch the answer is the difference it made. `(still changing: … moves)` means that something had not come to
  rest within the limit.
- `coverage` fails when something takes a tap and has no name, which VoiceOver and TalkBack cannot name either.
- `page-tap <css selector>` puts a finger on an element of the page. A page's `click()` in `eval` is no gesture, and
  Android's Back skips a page that was left without one.
- `measure bottom browser.toast top browser.phoneBar --is 12..40` is the distance from one frame's side to another's, in
  points; with one side it is where that side lies or how wide the control is, and `screen` is a target too.
  `pixel 50%,1% --is #000000` is the color drawn there. Use them for gaps, columns and bands a report was about.
- `drag <target> 0,300` stops before it lifts; `--ms 120` makes it a flick that lifts at its speed.
- `tap 12%,95% --then 30%,45% --after 120` taps again that soon after the first finger lifts, while things still move:
  every other touch waits for rest, so none of them finds a tap that an animation swallows. Flicks follow each other the
  same way: `touch 50%,60% 50%,20% --then 50%,60% 50%,20% --ms 80`.
- `run <file>` plays commands from a file and stops at the first that fails. A line that starts with `!` must be refused.
  `ios:`, `android:`, `phone:` and `tablet:` in front, or two of them, keep a line to where it holds. In `tap`, `touch`
  and `drag` a number with `%` is a share of the screen.

## Journeys

`script/regression/journeys/mobile/<journey id>.ui` plays a journey of the regression plan
([regression-journeys.md](regression-journeys.md)) on both systems.

```sh
script/mobile_journeys.py                            # both apps, two of each at once: 50 journeys in about six minutes
script/mobile_journeys.py --lanes 3                  # three of each; more simulators than MAC_SLOT_SIMS never start
script/mobile_journeys.py --only ios-settings-opens-pushes-and-closes
script/mobile_journeys.py ios --device "iPad Pro 11-inch (M5)" --os 26.5
script/mobile_journeys.py android --device tablet
```

In a file `{site}` is where the fixture pages are served, `{host}` the same without the scheme and `{port}` its port;
`{run}` is a word of this play alone. A first line `welcome` starts the app as for someone new. Besides the pages the
server has what only a journey needs (`Pages` in the script): `{site}/down/{run}/red.html` breaks off until someone has
opened `{site}/up/{run}/…`, `{site}/scriptless/red.html` runs no scripts, as a picture GitHub serves, and `{site}` answers as a sync server that offers every way to sign in and takes no code.
iOS shows the field for that server because the script starts it with `--show-sync-server`.

One run plays at a time on this Mac, and simulators are limited too: [build-slots.md](build-slots.md) says how the rest
wait and when an idle simulator is shut down. Stop yours (`mobile_ui.sh stop`) as soon as a check is done.

A failure prints the step, the reason and the path of a picture of the screen. To add a journey, write its file, play it
with `--only`, and list the file in the journey's `automated_by`
([script/regression/README.md](../script/regression/README.md)).

## How it works

| Part | Where |
| --- | --- |
| The commands, waiting, scrolling, refusals, differences | `Core/openarc-mobile-ui` (Rust, on the Mac), over `openarc_core::agent::{ui, report}` |
| What the iOS app answers | `Sources/BrowseriOS/Check`, only in Debug builds for the simulator |
| What the Android app answers | `Android/check`, which only the debug app depends on |

An app listens only when its launch names a port and a token: one JSON request a line on 127.0.0.1, one answer a line.
It serves primitives alone (`tree`, `touch`, `key`, `fill`, `reveal`, `rotate`, `tabs`, `eval`, …), so a new command is
written once, in the Rust tool.

- On iOS a finger is an event of the simulator's own touch screen, so the system's gestures, alerts and edge swipes take
  it. `rotate` turns the simulator itself.
- On Android a finger is an event of the app's front window. The app runs in `apksim`, or on a device named with
  `--device adb:<serial>`.
- `tree` says what `moving` is: a transition, a layer's animation or a rolling list on iOS; on Android whatever runs
  through the kit's `SpringValue` and `animate`, or a list. A new kind of motion on Android goes through the kit or calls
  `Motion.note`, or a touch will land in the middle of it.

A control gets its id where it is made: `accessibilityIdentifier` on iOS, `checkId` on Android. Give the same control the
same id in both apps.

## Limits

- No physical iPhone or iPad.
- iPhone Duo runs, and nothing here folds it: `agent-device fold` does.
- In `apksim` a page does not learn of `appearance dark` (the app itself does), `leave` is refused because nothing else
  runs there, and Android's edge swipe is the system's Back.
- `apksim` has no notifications, so `Android/check` puts a silent service in their place, and no public Downloads folder: a
  download there ends with an error. It does not change an app's own language either.
- A menu of iOS brings the on-screen keyboard with it here: the system lets a hardware keyboard, which the simulator has,
  type to choose an item. A phone without one shows none.
- `eval` and `wait --url` fail on a page whose security policy forbids `eval`; wait for `browser.page --value` there.
- `eval` on Android does not wait for a promise.
- The Android app on Chromium has the same interface and is not played: the tool starts the WebView build.
