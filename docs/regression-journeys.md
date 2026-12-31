# Regression journeys

Every defect and interface complaint reported against OpenArc has a **journey**: one user-visible behaviour, the steps
a person takes to see it, and the result that must show. A journey is played with a person's input (the system's
pointer, real keys, a finger) on every platform it applies to. A fix is done when its journey passes there; a check
that calls the handler and reads the model back does not count for a journey that needs the pointer.

The plan is [`script/regression/journeys.json`](../script/regression/journeys.json): 429 journeys that cover 833
reports from April to December 2026. Its fields, the validator and the naming of check steps are in
[`script/regression/README.md`](../script/regression/README.md). This page has the coverage, the first-priority list,
what today's checks cannot see, and the order in which to automate.

## Why the plan exists

The reports show three patterns:

- **A rebuilt interface lost behaviour that lived only in the old view code.** The same defects came back when the
  sidebar moved to AppKit, when the engine layer changed, and when the GPUI shell was written: tooltips clipped by the
  window, a tab in a closed folder, press feedback, the Library swipe, a Settings window without a close button. 190
  journeys hold reports from more than one date.
- **A fix was confirmed from a state dump while the screen still showed the defect.** The scenario checks press
  through the shell's control file and read the model: `sidebar-hide` passes when the flag is false, whatever is drawn
  and whether the button takes a click.
- **Windows and Linux were checked by scripts only.** The first click-through of the Windows build by a person found
  32 defects in one sitting: buttons that ignore a real click, hover that stays after the pointer leaves, tooltips
  with black corners. No step of the scenario at the time could have failed on them.

A journey names the behaviour once, for all platforms, and says what kind of input and observation a check needs to
catch it (`needs`). Its `status` says, per platform, whether a check with that input exists today.

## Reading a status

| Status | Meaning |
| --- | --- |
| `covered` (c) | A check plays the journey with the input it needs and asserts its result. The defect cannot come back unnoticed, provided someone runs the check. |
| `partly` (p) | A check touches the behaviour, but with synthetic input (a control-file press, an accessibility press, a posted message, a unit test's own event), or it asserts only part of the result, or it only saves a picture for a person to review. |
| `uncovered` (u) | Nothing plays it. |

No check runs by itself: there is no CI workflow and no release script calls a check. `covered` means "a check
exists", not "the last build passed".

## Playing the journeys today

Until a journey has its own step, an agent or a person plays it by hand from the plan: read `preconditions`, do the
`steps` with the real pointer and keyboard on an isolated copy, and compare with `expect`. The existing suites, by
platform:

**macOS** (`macos-gpui`)

```sh
./build.sh build && ./build.sh test                          # Swift unit tests of what the shell calls on the Mac
script/gpui_shell.sh test                                    # the shell's Rust tests (logic; no view is drawn)
script/ui_journeys.py --windowless                           # the journeys written as `openarc ui` commands, in memory, 12 s
script/ui_journeys.py                                        # most of them in a copy of the app, about 20 min
script/ui_journeys.py --pointer                              # their presses as system events, in the background
script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app            # engines, through pages and AX
script/gpui_shell/parity.py prepare .build/xcode/Build/Products/Debug/OpenArc.app
script/gpui_shell/parity.py run                              # background tier: AX presses, posted keys
OPENARC_PARITY_ALLOW_FRONT=1 script/gpui_shell/parity.py run --pointer   # real pointer; only on a free Mac
script/gpui_shell/parity.py run tab-row-press close-button-press         # named steps, after the ones they need
script/gpui_shell/parity.py run --area tabs,settings         # the steps of what a change touched
script/gpui_shell/parity.py run --area journeys              # the `openarc ui` journeys, in the scenario's copy
```

`--windowless` is for every edit of the shell, on the Mac, Linux and Windows ([quick-tests.md](quick-tests.md)), with no app built: the shell's real browser
window, in memory, over pages that only stand for an engine's. Each journey has a process and a home of its own and
the clock moves only as the commands need it, so none waits and every run is the same. What answers from outside is
made up too: the chat's assistant and its models, sign-in to an account, search suggestions, other browsers' data. `--pictures` keeps a picture of
each step, equal byte for byte from run to run on one machine; a failure keeps one with the outline of the window.
What it leaves to the other runs:

- the page: it stays blank, and its script does nothing but what `stand_in_pages/page.rs` knows of a fixture;
- the engine: focus between the page and the shell, a page's window over a control, real loads and errors;
- the system: windows, their blur and shadows, native menus, real keys and pointer, the clipboard and other apps.

In a copy, the files share one, with its tabs, bookmarks bar and windows closed between them; one that fails there is
played again in a new copy, and only that result counts. The first lines of a file say what else it needs
([script/regression/README.md](../script/regression/README.md)): `fresh` for a copy of its own, `in-memory` for what a
background copy cannot give, so those files play only with `--windowless`.

A fixture whose script opens a page or asks for a permission needs its reaction in `stand_in_pages/page.rs`. A command
the pages do not know fails and says so.

The journeys and the smoke test run in the background, on a virtual display of their own
([smoke-test.md](smoke-test.md)). The scenario run writes a report with each
step's picture beside the accepted reference's and their difference for a person to review, and always exits 0
([gpui-parity.md](gpui-parity.md)). Its pointer steps (hover, tooltips, menus, drags, window moves) are the closest
thing to these journeys on the Mac.

**Windows** (`windows`: the GPUI shell on the Chrome engine; `--engine=webkit` for WebView2)

```sh
script/gpui_shell.sh windows-build
script/gpui_shell/windows_check.py                           # the scenario of script/gpui_shell/checks.py
script/gpui_shell/windows_check.py person-sidebar-button-hides person-hover person-hover-leaves-to-page
script/gpui_shell/windows_check.py --area=tabs,settings      # the steps of what a change touched
script/gpui_shell/windows_check.py --ladybird                # with Ladybird's steps, which a run leaves out
script/gpui_shell/windows_check.py --engine=webkit
```

Most steps press through the control file. The `person-…` steps move the system's own pointer (`real-click`,
`real-move`, `real-drag` of `windows_check.ps1`) and wait until nobody has used the desktop for two minutes.
`windows_check.ps1 screen-shot` captures the screen as it is composed; no step calls it yet
([gpui-shell.md](gpui-shell.md#building-and-checking-on-windows)).

**Linux** (`linux`: the GPUI shell under Xvfb, or a real window)

```sh
script/gpui_shell.sh linux-build
script/gpui_shell/linux_check.py                             # the same scenario and flags, input through xdotool
script/gpui_shell.sh linux-run -- --wslg                     # a real window, for a journey played by hand
```

Xvfb has no window manager and no compositor: journeys about window moves, stacking, shadows and corners need the
real window ([gpui-shell.md](gpui-shell.md#building-and-checking-on-linux)).

**iOS, iPadOS and Android** (`ios`, `ipados`, `android`)

```sh
script/mobile_journeys.py                                    # the journeys in script/regression/journeys/mobile
script/mobile_journeys.py ios --device "iPad Pro 11-inch (M5)" --os 26.5
script/android.sh test                                       # Android's unit tests on the JVM
./build.sh ios-test --ios-destination 'platform=iOS Simulator,id=SIMULATOR-UUID'   # unit tests in a UIKit host
./script/run_ios_simulator.sh iphone                         # the app on a simulator, for journeys played by hand
```

`mobile_journeys.py` plays with fingers in simulators of its own ([mobile-ui-checks.md](mobile-ui-checks.md)). `android`
is named only by journeys that have been played there. The unit tests use real UIKit controls and no gestures. Journeys
with `device` in `needs` are played on a simulator
with real multi-touch input, or on a device ([mobile-foundation.md](mobile-foundation.md)).

**Website and server** (`web`)

```sh
(cd Website && npm test)                                     # the site's component tests
(cd Backend && cargo test && npm test)                       # unit and HTTP tests; sync against PostgreSQL
script/test_local_sync.sh                                    # clients against a local server
script/test_shell_sync.sh                                    # the desktop app's sync against the server
script/test_swift_sync.sh                                    # the Swift sync kit against the server
```

**The plan itself**

```sh
script/regression/validate.py                                # parses, ids unique, every named check exists
```

## Coverage

Journeys by area and platform, as `covered/partly/uncovered` (`script/regression/validate.py --markdown` prints this
table and the next).

| Area | Journeys | Mac | Windows | Linux | iOS | iPadOS | Android | web |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `window` | 47 | 6/36/5 | 3/28/7 | 4/26/8 |  |  |  |  |
| `tabs` | 52 | 13/39/0 | 10/40/2 | 13/37/2 |  |  |  |  |
| `pointer` | 17 | 0/16/1 | 0/14/0 | 0/14/0 |  |  |  |  |
| `menus` | 25 | 2/22/0 | 1/19/2 | 2/17/2 |  |  |  |  |
| `toolbar` | 28 | 4/24/0 | 2/25/1 | 3/23/2 |  |  |  |  |
| `commandbar` | 26 | 3/23/0 | 2/23/1 | 3/22/1 |  |  |  |  |
| `shortcuts` | 8 | 2/6/0 | 2/6/0 | 2/6/0 |  |  |  |  |
| `split` | 7 | 3/4/0 | 1/6/0 | 3/4/0 |  |  |  |  |
| `settings` | 17 | 6/11/0 | 6/9/2 | 6/9/2 |  |  |  |  |
| `onboarding` | 11 | 1/9/1 | 0/9/1 | 1/7/1 |  |  |  |  |
| `defaultbrowser` | 1 | 0/0/1 | 0/0/1 | 0/0/1 |  |  |  |  |
| `updates` | 7 | 0/3/3 | 0/3/3 | 0/3/2 |  |  |  | 0/1/0 |
| `sync` | 8 | 2/5/1 | 0/7/1 | 2/5/1 | 0/4/1 | 0/4/1 | 0/1/0 | 3/1/0 |
| `downloads` | 9 | 2/7/0 | 4/4/1 | 4/4/1 |  |  |  |  |
| `extensions` | 7 | 0/3/4 | 1/3/2 | 1/3/2 |  |  |  |  |
| `media` | 7 | 2/5/0 | 2/5/0 | 2/5/0 |  |  |  |  |
| `pages` | 22 | 9/5/8 | 6/11/5 | 10/7/5 | 0/1/1 | 0/1/1 | 0/1/0 |  |
| `chat` | 12 | 0/12/0 | 1/11/0 | 1/11/0 | 0/1/0 | 0/1/0 | 0/1/0 |  |
| `agents` | 4 | 2/1/1 | 1/3/0 | 2/2/0 |  |  |  |  |
| `other` | 22 | 7/14/1 | 7/11/4 | 7/11/4 |  |  |  |  |
| `l10n` | 3 | 0/3/0 | 0/3/0 | 0/3/0 | 0/1/0 | 0/1/0 | 0/1/0 |  |
| `perf` | 6 | 0/5/1 | 0/4/1 | 0/4/1 |  |  |  |  |
| `crash` | 12 | 1/7/4 | 0/9/3 | 1/8/3 |  |  |  |  |
| `ios` | 63 | 0/1/0 | 0/1/0 | 0/1/0 | 15/41/6 | 13/37/1 | 16/30/0 |  |
| `web` | 8 |  |  |  |  |  |  | 2/3/3 |
| **all** | 429 | 65/261/31 | 49/254/37 | 67/232/38 | 15/48/8 | 13/44/3 | 16/34/0 | 5/5/3 |

Read with the classes below: 37 of 340 journeys have no check on Windows, 38 of 337 on Linux and 31 of 357 on the
Mac. Most of the others are `partly`: their file shows that the interface does the right thing with a click given
inside the app, not that a real click arrives. The files are played in memory on all three systems.

## First priority: the p0 journeys

92 journeys a person meets in the first five minutes. `c` covered, `p` partly, **u** uncovered; an empty cell means the
journey does not apply there.

| Journey | Behaviour | Needs | Mac | Windows | Linux | iOS | iPadOS | Android | web |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `window-sidebar-resize-limits` | The sidebar opens 228 pt wide and its edge drags between its least width (169 pt on the Mac, 152 pt elsewhere) and 500 pt | real-pointer, geometry | p | p | p |  |  |  |  |
| `window-sidebar-resize-follows-pointer` | The sidebar edge, the page and the bars follow the pointer live in both directions of a resize drag | real-pointer, screenshot, geometry | p | p | p |  |  |  |  |
| `window-sidebar-resize-handle-line-on-hover` | The sidebar resize line shows only after the pointer rests on the gap; a drag starts at once, follows the pointer and freezes row hover | real-pointer, screenshot, geometry | p | p | p |  |  |  |  |
| `window-sidebar-toggle-button-hides-and-shows` | The sidebar button hides the sidebar on a real click and pins it back from the floating sidebar | real-pointer, geometry | p | p | p |  |  |  |  |
| `window-sidebar-toggle-keeps-page-position` | Toggling the sidebar many times keeps the page where it is drawn and where it takes clicks | real-pointer, real-keyboard, screenshot, geometry | p | p | p |  |  |  |  |
| `window-full-screen-button-enters-full-screen` | The green window button puts the window into the system's full screen, not a zoom | real-pointer | p |  |  |  |  |  |  |
| `window-close-button-closes-each-window` | The close button closes the window it belongs to, an incognito window and the main window alike | real-pointer | p | p | p |  |  |  |  |
| `window-overlays-above-page` | The command bar, the find bar and tooltips are drawn above the page | real-pointer, screenshot | p | p | p |  |  |  |  |
| `window-hover-sidebar-slides-in-and-out` | The hidden sidebar floats in from the window's edge, stays under the pointer, resizes by its edge and slides fully out when the pointer leaves for the page | real-pointer, screenshot, geometry | p | p | p |  |  |  |  |
| `window-close-shortcut-closes-tabless-window` | The Close Tab shortcut closes a window that shows no tab | real-keyboard | p | p | p |  |  |  |  |
| `window-drag-areas-move-the-window` | Empty chrome (sidebar header and free space, bookmarks bar, Spaces row, window margins) moves the window; the page, the resize handle and a dragged tab do not | real-pointer, geometry | p | p | p |  |  |  |  |
| `tabs-close-button-closes-tab` | A click on a tab's close button removes the tab at once, and new tabs and reload keep working | real-pointer | p | p | p |  |  |  |  |
| `tabs-close-button-shows-on-row-hover` | A tab's close button shows only while its row is hovered, and gets its own fill only under the pointer | real-pointer, screenshot, geometry | p | p | p |  |  |  |  |
| `tabs-new-tab-row-states` | The New Tab row looks like an unselected tab row, is highlighted only under the pointer, and is the selected row while the command bar is open | real-pointer, screenshot | p | p | p |  |  |  |  |
| `tabs-page-opened-tab-becomes-selected` | A tab a page opens in front becomes the selected row; one opened in the background leaves the selection alone |  | p | p | p |  |  |  |  |
| `tabs-switch-and-close-without-flash` | Switching tabs or closing the shown tab replaces the page at once, in one frame, with no blank, grey or foreign frame | real-pointer, screenshot | p | p | p |  |  |  |  |
| `tabs-create-menu-every-item-does-its-work` | Every item of the create menu opens what it names |  | c | c | c |  |  |  |  |
| `tabs-space-menu-manage-and-delete-asks` | Delete Space is disabled for the only Space and asks before it takes one with tabs |  | c | c | c |  |  |  |  |
| `pointer-traffic-lights-hit-area` | The window buttons in the sidebar header react to hover and clicks exactly where they are drawn | real-pointer, screenshot | p |  |  |  |  |  |  |
| `pointer-tab-shows-on-press` | A tab shows on the press, not the release, and a press that moves still drags the row | real-pointer, screenshot | p | p | p |  |  |  |  |
| `pointer-chrome-engine-page-hit-testing` | On the Chrome engine a click reaches the page of every tab, and nothing of the engine's hidden window reacts to the pointer | real-pointer, screenshot | **u** | p | p |  |  |  |  |
| `pointer-hover-after-popover-closes` | After a menu or a popover closes, hover is where the pointer is: no stray row, no lit button, and the address row's buttons still appear | real-pointer, screenshot | p | p | p |  |  |  |  |
| `pointer-hover-clears-entering-page` | A button's hover clears as soon as the pointer moves from it onto the page | real-pointer, screenshot | p | p | p |  |  |  |  |
| `pointer-chrome-buttons-real-click` | Every button of the window's chrome reacts to a real click | real-pointer | p | p | p |  |  |  |  |
| `menus-tab-row-context-menus` | A tab's context menu shows shortcuts only on the current tab, offers New Folder on a pinned tab and lists Remove Favorite after Close Tab | real-pointer | p | p | p |  |  |  |  |
| `menus-address-row-context-menu` | The address row's context menu opens in the sidebar and in the toolbar and switches the toolbar, the full URL and the bookmarks bar | real-pointer | p | p | p |  |  |  |  |
| `menus-popups-without-the-systems-frame` | Menus, popovers and floating panels show only their own card, without the system's window frame | screenshot, geometry |  | p |  |  |  |  |  |
| `toolbar-header-buttons-hover-and-press-feedback` | Sidebar header buttons show only an icon at rest, a flat fill under the pointer and their own press effect | real-pointer, screenshot | p | p | p |  |  |  |  |
| `toolbar-back-and-forward-buttons-navigate` | Back and Forward go one page back and forward on one click, in the toolbar and in the sidebar header | real-pointer | p | p | p |  |  |  |  |
| `toolbar-reload-button-reloads-and-stops` | The Reload button reloads the page, is a Stop button while the page loads, and rotates while held | real-pointer, screenshot | p | p | p |  |  |  |  |
| `toolbar-address-click-opens-command-bar` | A click on the toolbar's address opens the command bar on the page's URL | real-pointer | p | p | p |  |  |  |  |
| `toolbar-copy-url-button-copies-and-releases` | Copy URL copies the page's address on one click, shows a checkmark for about a second and returns to rest | real-pointer, screenshot | p | p | p |  |  |  |  |
| `toolbar-site-control-center-button-toggles-popover` | The Site Control Center button opens its popover under itself on one click, and the next click closes it for good | real-pointer, geometry | p | p | p |  |  |  |  |
| `toolbar-split-view-button-opens-split-menu` | Split View is the toolbar's last button, after Site Control Center; it opens a menu of four directions, and the new pane appears on the chosen side | real-pointer | p | p | p |  |  |  |  |
| `toolbar-empty-space-drags-window` | Only the link icon copies and only the address opens the command bar: the rest of the toolbar drags the window | real-pointer, geometry | p | p | p |  |  |  |  |
| `toolbar-sidebar-address-row-hover-buttons` | Hovering the sidebar's address row shows exactly two buttons, Copy URL and Site Control Center, and both work | real-pointer, geometry | p | p | p |  |  |  |  |
| `toolbar-address-hover-highlight` | The address shows the same padded hover highlight in the sidebar and in the toolbar, and its text stays put | real-pointer, screenshot | p | p | p |  |  |  |  |
| `toolbar-bookmarks-survive-restarts` | Bookmarks changed after a restart are still changed after the next one | two-launches | c | p | **u** |  |  |  |  |
| `commandbar-opens-focused-on-shortcut` | Cmd+T (Ctrl+T) pressed over a page opens the command bar with the keyboard in its field | real-keyboard | p | p | p |  |  |  |  |
| `commandbar-shortcut-toggles-closed` | A second Cmd+T (Ctrl+T) closes the command bar without making a tab | real-keyboard | p | p | p |  |  |  |  |
| `commandbar-new-tab-button-opens-and-stays` | The New Tab row opens the command bar on a full click and closes it on the next click | real-pointer | p | p | p |  |  |  |  |
| `commandbar-opens-over-sidebar-address-row` | A click on the sidebar's address opens the editor right over that row with the whole URL selected | real-pointer, geometry | p | p | p |  |  |  |  |
| `commandbar-space-types-a-space` | Space types a space in the command bar at any point of the text | real-keyboard, unit | p | p | p |  |  |  |  |
| `commandbar-arrow-keys-move-selection` | Down and Up move the highlighted row, reach the answer card, and Return opens what is highlighted | real-keyboard | p | p | p |  |  |  |  |
| `commandbar-return-opens-address-or-search` | Return opens a typed address as a page and anything that is not an address as a search | real-keyboard, unit | p | p | p |  |  |  |  |
| `commandbar-closes-on-escape-sidebar-click-and-page-click` | While the command bar is open the page ignores the pointer, the sidebar stays live, and Escape, a sidebar click or a page click closes the bar | real-pointer | p | p | p |  |  |  |  |
| `commandbar-rows-hover-highlight-and-list-height` | Only whole rows exist under the pointer: the hovered row alone lights up, the fifth row is not clipped and no sixth row peeks out | real-pointer, screenshot, geometry | p | p | p |  |  |  |  |
| `shortcuts-text-field-editing-keys` | Text fields of the shell take the standard editing keys on any keyboard layout, and their caret blinks | real-keyboard, screenshot | p | p | p |  |  |  |  |
| `shortcuts-sidebar-toggle-and-save-page` | Cmd+S or Ctrl+S toggles the sidebar from the page and from the shell, and Save Page As is the same key with Shift | real-keyboard | p | p | p |  |  |  |  |
| `shortcuts-tab-switcher` | Control+Tab opens the tab switcher and steps through recent tabs; letting go of Control shows the chosen one | real-keyboard | p | p | p |  |  |  |  |
| `shortcuts-numbers-show-the-tab-at-that-place` | Cmd+1 to Cmd+8 (Ctrl) show the tab at that place and Cmd+9 the last one |  | c | c | c |  |  |  |  |
| `shortcuts-reopen-closed-tabs-in-order` | Cmd+Shift+T (Ctrl+Shift+T) brings closed tabs back, the last closed first |  | c | c | c |  |  |  |  |
| `settings-window-opens-and-closes` | Settings opens as a fixed-size window with a visible close button, and the button and the close shortcut close it | real-pointer, screenshot | p | p | p |  |  |  |  |
| `settings-switches-keep-their-values-after-a-relaunch` | Every switch of Settings keeps the value it was given after a relaunch |  | c | c | c |  |  |  |  |
| `onboarding-first-launch-shows-only-the-welcome` | The first launch shows the welcome alone, asks for no keychain password, and opens one browser window after it | installer, two-launches | p | p | p |  |  |  |  |
| `onboarding-welcome-steps-advance-with-one-primary-button` | Every welcome step is a flat, unclipped page with one primary button that Return presses | screenshot, geometry | p | p | p |  |  |  |  |
| `onboarding-import-lists-each-found-browser-once` | The welcome's import step and Settings list every browser found on the machine once, most recently used first | screenshot, unit | p | p | p |  |  |  |  |
| `onboarding-chrome-import-brings-passwords-and-working-sign-ins` | Import from Chrome brings bookmarks, passwords and sign-ins, and imported sites open signed in | unit, network | p | p | p |  |  |  |  |
| `onboarding-chrome-import-keeps-bookmarks-flat-and-pins-only-chosen-sites` | After an import from Chrome the bookmarks sit on the bar as they were and only the chosen sites enter the sidebar | unit | p | p | p |  |  |  |  |
| `onboarding-safari-import-reads-the-export-file` | Import from Safari reads Safari's export ZIP without Full Disk Access and keeps folders and the Reading List | unit | p |  |  |  |  |  |  |
| `onboarding-arc-import-brings-every-profiles-spaces-and-themes` | Import from Arc brings each ticked profile's Spaces, pinned tabs, folders, favorites and themes, once | screenshot, unit | p | p |  |  |  |  |  |
| `defaultbrowser-set-as-default-keeps-browser-running` | Set OpenArc as default opens the system's default-browser choice, and OpenArc keeps running with its window and tabs | real-pointer, installer | **u** | **u** | **u** |  |  |  |  |
| `updates-automatic-check-finds-and-offers-a-new-version` | With Automatic Updates on, a newer release is found, downloaded and offered without any action | network, installer | p | p | p |  |  |  |  |
| `updates-restart-and-update-relaunches-into-one-window` | Restart and Update installs the update and comes back as one window with the session kept | network, installer, two-launches | p | p | p |  |  |  |  |
| `updates-refused-update-says-update-failed-and-offers-the-download` | Restart and Update never does nothing: an update that cannot be installed shows Update Failed with Download Update | network, installer | p | p | p |  |  |  |  |
| `updates-check-for-updates-and-channel-change-always-answer` | Check for Updates is always enabled, and a manual check or a channel change always shows what it is doing | network, installer | **u** | **u** | **u** |  |  |  |  |
| `sync-account-pane-offers-providers-and-email-behind-a-button` | The signed-out account pane shows every sign-in method with its logo, focuses no field by itself, and shows the e-mail field only after its own button | screenshot, device, network | c | p | c | p | p | p |  |
| `sync-sign-in-on-a-fresh-release-install-reaches-the-server` | On a freshly installed release build, e-mail sign-in completes against the production server and sync starts | real-keyboard, network, installer | p | p | p |  |  |  |  |
| `sync-provider-sign-in-through-the-web-completes` | Continue with Apple, Google or GitHub opens the provider's page from openarcbrowser.app and ends signed in | unit, network | p | p | p | p | p |  | p |
| `pages-render-at-full-size` | A page fills its whole page area at every zoom level, after a tab switch, a Space change and a reload | screenshot, geometry | c | p | c |  |  |  |  |
| `pages-internal-pages-open-under-openarc-scheme` | Internal pages open from `openarc://` addresses, and `chrome://` addresses show as `openarc://` |  | p | p | p |  |  |  |  |
| `pages-leaving-a-page-with-changes-asks` | Closing a tab whose page has unsaved changes asks, and Cancel keeps the tab |  | c | c | c |  |  |  |  |
| `agents-controls-kept-for-the-person-refuse-commands` | An agent's click, key or setting never answers a question or changes a switch kept for the person |  | c | p | c |  |  |  |  |
| `other-one-instance-and-clean-quit` | A second launch keeps one OpenArc, and Quit ends the app with every helper process | real-keyboard, two-launches | p | p | p |  |  |  |  |
| `perf-launch-time` | The first window is on screen within 3 s of launching the app |  | p | p | p |  |  |  |  |
| `crash-launch-stays-alive` | The app launches, shows a window with a loaded page and stays alive, also with an extension installed |  | p | p | p |  |  |  |  |
| `crash-quit-and-relaunch` | Quitting and launching again ends the process cleanly every time | two-launches | p | p | p |  |  |  |  |
| `crash-fullscreen-round-trip` | The window enters and leaves full screen with its own chrome, also while the app is not active |  | p | p | p |  |  |  |  |
| `crash-tab-drag-across-sections` | Dragging a tab back and forth across the favorites, the pinned and the Today lists never crashes the app | real-pointer, unit | p | p | p |  |  |  |  |
| `crash-release-build-pages` | Pages load and run JavaScript in the release build as it ships | installer | p | **u** | **u** |  |  |  |  |
| `crash-leave-video-tab` | Leaving and closing a tab that plays video works on every engine |  | p | p | p |  |  |  |  |
| `ios-launch-takes-touches-without-abort` | The app launches cold and takes taps, typing and scrolling without aborting, in every fold state | device, two-launches |  |  |  | p | p | p |  |
| `ios-onboarding-is-gone-through-once-without-a-skip` | Everyone goes through the welcome once: no step has a Skip, and it does not come back | device |  |  |  | c | c | c |  |
| `ios-tabs-open-switch-close-and-restore` | Tabs open from New Tab, switch and close in the switcher, and come back after a relaunch | device, two-launches |  |  |  | p | p | p |  |
| `ios-edge-swipe-goes-back-or-closes-tab` | A swipe from the screen's edge goes back and forward in history, and closes the tab when there is no history | device |  |  |  | p | p | p |  |
| `ios-bar-controls-open-their-panels` | The bottom bar's three controls sit in their places and open the switcher, search and the page menu | geometry, device |  |  |  | p | p | p |  |
| `ios-search-opens-suggests-and-navigates` | Search opens with the keyboard, lists tabs and web suggestions, and a chosen suggestion opens in a new tab | unit, device, network, two-launches |  |  |  | p | p | p |  |
| `ios-default-browser-choice-and-links-from-other-apps` | OpenArc can be chosen as the default browser from its own button, and links from other apps open in a tab | device, installer, two-launches |  |  |  | p | p |  |  |
| `ios-settings-opens-pushes-and-closes` | Settings opens from the switcher's bar, every screen it pushes goes back by button and by edge swipe, and Done closes it | device |  |  |  | p | p | p |  |
| `ios-account-sign-in-with-apple` | Sign in with Apple keeps its system sheet up and signs the account in with sync on | device, network |  |  |  | p | p |  |  |
| `ios-account-sign-in-options-and-readable-error` | Account & Sync is a laid-out screen that offers the server's sign-in options and names a network failure in one sentence | screenshot, device, network |  |  |  | p | p | p |  |
| `web-download-buttons-serve-the-latest-stable-disk-image` | Every download button on the site serves the newest stable build as a notarized disk image, with no account | network, installer |  |  |  |  |  |  | p |

## What today's checks cannot see

Each class below is a way a defect passes every existing check. The numbers count journeys of the plan.

### 1. A real click through the system's hit test

140 journeys need the system's pointer (`real-pointer`); 130 of them apply to Windows and Linux, where 13 have no
check at all and the rest are touched only by control-file presses or, for ten, partly asserted by the `person-…`
steps. A control-file press reaches the handler whatever lies over the control. A posted window message skips the
system's hit test, so a button inside a window-drag area, under the page's child window or under a transparent
overlay still passes. An accessibility press on the Mac is dispatched inside the window at the element's center and
skips the window's own event delivery.

Needs: the system's pointer moved and pressed where a person would (`person_click` and friends on Windows and Linux,
the `--pointer` tier on the Mac), the control found by its accessibility identifier or the control file's `anchor`,
and the result read from `state`. Journeys: `pointer-chrome-buttons-real-click`,
`window-sidebar-toggle-button-hides-and-shows`, `toolbar-copy-url-button-copies-and-releases`.

### 2. Hover, and leaving across a page's own window

94 journeys rest the pointer on something or move it away. Hover exists only while the system's pointer is over the
window; the page is a child window (a native view on the Mac), so the shell hears of the pointer leaving through a
different path than a move inside it. Stuck hover, hover on the wrong row, buttons that vanish under the pointer and
tooltips that never show all need a pointer that travels: onto the control, across the gap, onto the page, out of the
window.

Needs: `person_move` in steps (not a jump), a `hovered` state field for every hoverable control (the shell reports it
for toolbar buttons today), and a screen capture where the fact is a fill color. Journeys:
`pointer-hover-clears-entering-page`, `pointer-hover-after-popover-closes`, `tabs-close-button-shows-on-row-hover`,
`commandbar-rows-hover-highlight-and-list-height`.

### 3. Pop-up windows as the screen composes them

Tooltips, menus, popovers, the command bar and the downloads tray are separate windows on Windows and Linux. Where
they sit against their control and the screen's edge, their corner radius, what shows at the corners, their shadow
and whether they stay above the right window are facts of the composed screen. The scenario's capture on Windows
(`PrintWindow`) is not what the compositor draws, Xvfb has no compositor, and no check reads a picture: 213 journeys
need `screenshot` or `geometry`, 169 of them on Windows and Linux.

Needs: the composited capture (`windows_check.ps1 screen-shot`; a compositor on the Linux display), each pop-up's
frame in `state` beside its anchor's, and assertions on regions: the four corner pixels of a tooltip's bounding box,
the hovered row's fill, a frame inside the screen. Journeys: `menus-tooltip-window-transparent-outside-bubble`,
`menus-tooltip-stays-on-screen`, `commandbar-compact-editor-matches-address-field`,
`settings-switches-toggle-and-centre`.

### 4. Drags, resizes and window management

41 desktop journeys drag or hold a press: tab rows between sections and windows, the sidebar's edge, a split's
divider, the window by its empty chrome. On Windows and Linux only the toolbar's empty space is dragged by a step. A
drag needs a press, a path with intermediate points and a release from the system, with the window frame and the
session order read afterwards. Window moves, maximize, snap and full screen also need a window manager on Linux.

Journeys: `window-drag-areas-move-the-window`, `window-sidebar-resize-follows-pointer`,
`pointer-tab-drag-between-sections`, `crash-tab-drag-across-sections`.

### 5. First run, installer, update: flows over two launches

39 journeys need an installed build or a quit and a second launch (`installer`, `two-launches`): the first launch on
an empty profile, import from another browser, "set as default" keeping the browser alive, an update that is found,
installed and comes back as one window with its session, the chosen app icon surviving it. Every scenario starts from
a fixture profile in a development layout, so none of this is played.

Needs: a clean machine or user account per run, the real installer or package, a test update feed with a newer
build, and a step that counts windows and processes after the relaunch. Journeys:
`onboarding-first-launch-shows-only-the-welcome`, `updates-restart-and-update-relaunches-into-one-window`,
`defaultbrowser-set-as-default-keeps-browser-running`.

### 6. Release-signed builds

Development copies differ from what ships: entitlements, the hardened runtime, the compiled-in server address, the
package's layout. A release build without the sync server's address signed nobody in; a release build without the
renderer's JIT entitlement loaded no page. Checks run on Debug copies with their own bundle id.

Needs: one pass of the p0 journeys on the artifact that will be published, before it is published. Journeys:
`sync-sign-in-on-a-fresh-release-install-reaches-the-server`, `crash-release-build-pages`,
`updates-built-bundle-is-signed-carries-its-engine-and-launches`.

### 7. Real keys, layouts and focus

24 journeys need real key events: a shortcut pressed while a page holds the keyboard, text fields on a non-Latin
layout, the tab switcher held with Control, focus after a pop-up closes. Posted keys go to a window the script chose
and bypass layout translation and the page. The `page_shortcut` and `keys-…` steps already use real keys over a page
on Windows and Linux; nothing switches the layout.

Journeys: `shortcuts-sidebar-toggle-and-save-page`, `shortcuts-text-field-editing-keys`,
`commandbar-opens-focused-on-shortcut`.

### 8. Localization walks

No step switches the interface language and looks. A walk sets each shipped language, opens every surface (sidebar,
Settings panes, menus, the welcome, dialogs) and checks two things: no label is clipped or overflows its control at
the narrowest sidebar and window, and a reviewer has read the strings for meaning. Journeys:
`l10n-russian-clear-label-fits-sidebar`, `l10n-russian-translations-keep-meaning`,
`l10n-language-picker-switches-at-once`.

### 9. Touch gestures

53 journeys need a simulator or a device with real multi-touch: the search sheet dragged with the keyboard, edge
swipes, the tab switcher's motion, the fold. The iOS unit tests send control actions, not touches.

## Order of automation

Automate p0 first, platform by platform, starting where a person has looked least. Each step follows the naming
convention of [`script/regression/README.md`](../script/regression/README.md) (`j-<journey id>`), so the validator
ties it to its journey.

1. **Windows and Linux, p0 with the real pointer.** Extend the `person-…` steps of `checks.py` to every p0 journey
   with `real-pointer` (37 journeys there): each toolbar button, tab rows and their close buttons, the New Tab row, the
   command bar's rows, context menus chosen by pointer, Settings' close button, window drags. These need only what
   exists: `anchor`, `person_click`, `person_move`, `person_drag`, `state`. Add `hovered`, pop-up frames and the
   pressed control to `state` as the steps ask for them.
2. **Windows and Linux, p0 with pictures.** Call the composited capture after pointer steps and assert regions:
   pop-up corners, hover fills, the page's size inside its area (`pages-render-at-full-size`). Give the Linux display
   a window manager and a compositor.
3. **A session nobody uses.** The real-pointer steps wait for an idle desktop. A dedicated Windows session (a virtual
   machine or a second signed-in user) and the Linux display let them run on every build instead of when the laptop
   is free.
4. **Release flows, all desktop platforms.** One scripted pass on the published artifact: install, first launch,
   import, sign in, set as default, update to a newer test build, relaunch, count windows.
5. **The Mac, p0.** Run the pointer tier of `parity.py` for the p0 journeys on a free Mac or a virtual one, and make
   a failed expectation fail the run for those steps. Play the same steps against the GPUI interface alone, where three
   p0 journeys have no check.
6. **iOS and iPadOS, p0.** Simulator runs with real touch input for the eleven p0 journeys: launch and touch, tabs,
   search, the bar's controls, Settings, sign-in.
7. **p1, in the same order,** then p2 where a picture comparison is cheap.
8. **A gate.** The release scripts refuse to publish while a p0 journey of the platform fails or was not played.

## Keeping the plan current

- A new report joins the journey that tests the same thing, or gets a new one; the validator, given the catalogue,
  fails while a report is in no journey.
- A change that adds a check step for a journey lists the step in the journey and moves its status in the same
  change.
- A journey whose behaviour was changed on purpose is rewritten, not deleted; its id stays.
- Three journeys describe behaviour that was asked for and then left as it is (`note`: "declined by the owner"). They
  are `p2` and document the decision.
