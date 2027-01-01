# Desktop compatibility

Compare the same OpenArc scenario across GPUI builds, engines, operating systems, macOS versions, Mac architectures and Windows architectures. Keep each attempt, including partial runs. Use a new directory for each build.

## Collect the reports

Run the [Mac UI scenario](gpui-parity.md) on an isolated copy against the accepted reference. Save its `results.json` with the captures, curves and strips. Use `ui: gpui` for a Mac comparison against the stored reference. The matrix also accepts `ui: appkit+gpui` for archived comparisons between two copies. Run the pointer steps when the Mac is free. Repeat motion checks in Release. Inspect the same state, input, curve shape, onset within one frame and end within 16 ms. Record the observed frame rate.

Keep the [smoke test](smoke-test.md) `report.json` for each engine. On Windows and Linux, save the [GPUI checks](gpui-shell.md) `results.json` and screenshots from `windows_check.py` and `linux_check.py` before the next invocation overwrites them. Record `--engine=webkit` as `webview2` on Windows and `webkitgtk` on Linux. Keep Xvfb and the live desktop separate.

Put `runs.json` next to the reports. Use metadata from the tested binary and host. Set `build` to its commit plus build configuration or binary hash. For older evidence with no binary ID, use an explicit unknown label with the archive ID. Never substitute the current checkout. Reports can contain local paths, page data and account details. Keep inputs and output local.

```json
{
  "runs": [
    {"id":"mac-ui","platform":"macos","version":"26","arch":"arm64","ui":"gpui","engine":"chrome","mode":"native","build":"build-41-debug","kind":"ui","source":"ui/results.json"},
    {"id":"mac-web","platform":"macos","version":"26","arch":"arm64","ui":"gpui","engine":"webkit","mode":"native","build":"build-41-debug","kind":"smoke","source":"webkit/report.json"},
    {"id":"win","platform":"windows","version":"11","arch":"x86_64","ui":"gpui","engine":"chrome","mode":"native","build":"build-41-win","kind":"desktop","source":"win/results.json"},
    {"id":"win-arm","platform":"windows","version":"11","arch":"arm64","ui":"gpui","engine":"chrome","mode":"native","build":"unbuilt","kind":"skip","reason":"No ARM64 device available"}
  ]
}
```

Each `id` identifies one attempt. Set `profile` to the initial profile state (for example `fresh`, `restored` or `seeded`). Older reports without that field show `unknown`. For a direct Ladybird launch on Linux or Windows, use `engine: ladybird` and `kind: desktop`. The first successful `ladybird-page` check confirms the visible tab's engine. Earlier captures remain under review.

`source` paths resolve from the manifest. Use `native` or `emulated` for runtime checks, including `emulated` for `x86_64` on Apple silicon with Rosetta. For `skip`, record the intended `mode` and `reason`.

For a Mac `build.sh` log or the bundle architecture check, use `kind` `build`, `engine` `bundle` and `mode` `build-only`. A Debug or Release completion line gives `built` for `build` only. The separate Mach-O summary gives `built` or `fail` for `bundle-architecture`. A failed architecture check in `smoke` leaves other passing steps at `review`. Record missing hardware with `skip`, including after successful cross-compilation. Cover macOS 13 and later through 26 on `arm64` and `x86_64`, Windows `x86_64` and `arm64`, and Linux. Include `chrome`, `ladybird` and the system web view where targeted.

## Generate the matrix

```sh
python3 script/desktop_compatibility.py .build/runs.json > .build/desktop.csv
python3 -m unittest discover -s script -p 'test_desktop_compatibility.py'
```

Pivot the CSV by `scenario` and `(id, engine)`. Every cell keeps `build` and `mode`. For observed checks, `source` points to the log or to the exact JSON entry with a JSON Pointer. `sha256` identifies the original report. Keep old and new runs in one manifest to see missing coverage. A successful command means the input parsed. Read the `status` column for failures.

Start with the shared steps in `script/gpui_shell/checks.py`. Select a favorite, pinned and temporary tab. Open New Tab, type `47731` and press Escape. Collapse and expand a folder, reload, find text, hide and show the sidebar, switch Spaces and open Downloads. Exercise the same steps on the Mac GPUI copy. Compare address clicks on both sides and in the toolbar, Open Location with the sidebar hidden, and Add Split View. Add regression steps to the relevant runner and keep their names stable. `COMMON` preserves shared rows in filtered runs. The union of all reported steps adds the others.

On macOS, run `address-edit`, `address-submit`, `address-library`, `address-split`, `address-split-submit`, `address-split-click`, `address-split-closed`, and `address-split-page-key` in order. After Escape, B must reach only the newly opened pane. Check each interface's titles in `results.json` to confirm they read `Address Blue` and `Address Orange B`. Repeat with the sidebar on each side and with the toolbar. After submitting a new address, confirm the new page receives keyboard input and the other pane stays unchanged.

Check shared links against an isolated local API. Click a real `openarc://share/<id>` anchor in the main document, cancel, then repeat and open a Split View. Verify both URLs, the divider position, and the focused pane after relaunch. Repeat in an iframe and a private window, record a trusted click in the source document, and expect no API read, no dialog, and no navigation. Test `target="_top"` separately. Delay the response for an Easel and change Space or account, then confirm the new destination receives no tab.

On WebView2 and WebKitGTK, run `download`, `download-library`, and `download-library-closed` in order. Verify the downloaded file on disk, and inspect the Library screenshot for `paper.pdf` without the directory. Next, run `zoom-page`, `zoom-in`, and `zoom-reset`. At 100%, the engine must report `0.000` or `-0.000`.

The `check` column preserves the exact runner name. Related checks share a `scenario`, including `find-in-page`, `find-matches` and `ladybird-find`. Their assertions can differ. Desktop steps follow the engine under test, including switches back.

Smoke checks keep `pass`, `warn`, `fail` and `skip`. Desktop checks use `ok` and `problems`. Missing activation evidence and captures without assertions need `review`. Mac UI comparisons get one joint result. Fields such as `run_problem` and explicit mismatches give `fail`. Screenshots, motion and background notices need `review`, including at zero pixel difference. A missing check is a `skip` with a `reason`. Inspect failures, warnings, reviews and skips before drawing conclusions.

## Interface language and sign-in

Run `settings-language` with the system language, then with an explicit language. Check the translated pane immediately, then relaunch to check persistence. Keep the voice search and website language choices independent. For `email-sign-in`, use an isolated profile with providers configured. Verify that email is a button and that the server editor is absent. For `email-entry`, press the button and verify the field and code request action without sending a message.

| Platform | Runtime | Language | Initial account view | Email entry |
| --- | --- | --- | --- | --- |
| macOS 26.7.1 arm64 | Native AppKit, WebKit | Russian | Button visible | Field and code request visible after click |
| Windows 11 x86_64 | Native GPUI, Chrome | German override | Button visible | Skipped, capture covered the initial pane |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb | Russian from system preferences | Button visible | Skipped, capture covered the initial pane |

Observed on 2026-12-17 with Debug build `93ea48c5d`. The macOS arm64 Release bundle was built and signed. No emulated desktop run was performed. The iPhone Duo simulator additionally verified switching to German and back to the system language after relaunch.

### App language search

On 2026-12-17, the Debug builds with the language picker changes on top of `a5309bfcd` returned both Français and Français (Canada) for `fren` on all three native desktops above. On macOS, the Russian interface showed `Система (English)` and clearing the search restored the list. On Linux, the picker showed `Система (Русский)` with the system option selected. Windows used a German app override. The macOS Release build was signed but was not used for UI checks. No emulated desktop run was needed.

### Live app language changes

On 2026-12-17, Debug builds based on `17d421f84` applied a language choice in the running application. The settings controls and browser navigation changed language while the current page stayed open.

| Platform | Runtime | In-session switch |
| --- | --- | --- |
| macOS 26.7.1 arm64 | Native AppKit, WebKit | Russian to French, including the address bar translation hint and update card. French persisted on the next launch. |
| Windows 11 x86_64 | Native GPUI, Chrome | German to French |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb | Russian to French |

The macOS arm64 Release build was signed and checked at build time only. No desktop emulation was used. On the iPhone simulator the interface switched from system English to German and back, preserving all three tabs.

## Background agent tabs

On 2026-12-18, macOS 26.7.1 arm64 Debug builds based on `ab77280d8` ran the
same seven smoke checks on isolated copies. The agent opened and followed a
new tab, switched targets, entered dates and times, dragged, read changes and
handed a tab back. The selected tab stayed put. The foreground sampler recorded
no activations of the copy.

| Platform | Mode | Engine | Checks |
| --- | --- | --- | --- |
| macOS arm64, AppKit | Native | Chrome 160.0.8195.45 | 7 passed |
| macOS arm64, AppKit | Native | WebKit | 7 passed |
| macOS arm64, AppKit | Native | Ladybird | 7 passed |
| macOS arm64, GPUI | Build only | Chrome | Compiled with the desktop bundle |
| Windows and Linux, GPUI | Skipped | Chrome | The remote build host reset the SSH connection |

No emulated runs. The checks used fixture values for passwords and one-time
codes. They did not authenticate a real account or exercise Touch ID.

### Popup ownership and concurrent sessions

The 2026-12-18 rerun on macOS 26.7.1 arm64 used Debug build
`37b9e01e60067509ec6084e4ff7051c46546bd400f0bcf2f4f3ced72a8ad609d`
based on `c4f82e1f4`. Each native AppKit run passed the seven checks above.
The agent copy was never frontmost in 34 samples on Chrome 160.0.8195.45,
33 on WebKit and 50 on Ladybird. Chrome also preserved the POST body,
referrer and opener policy when a form opened another tab. A delayed popup
went to its initiating session. A concurrent session's tab stayed out of
the first session's change report. A click on the visible page opened a
selected tab outside Agents. A separate background press on Stop closed
the agent socket. GPUI on macOS was build-only. No emulated runs.
The Linux and Windows build host remained unavailable over SSH.

## Person input

The `person-*` steps of `script/gpui_shell/checks.py` press the window's basic controls with the system's own
pointer and keyboard: the sidebar's button, Ctrl+S from a page, the toolbar's address, the site control center
opened and closed by its button, hover and its leave to the page, Copy URL, Back and Forward, the Split View menu, a
drag of the toolbar's empty place, a tab's row, New Tab and a suggestion's row of the command bar, Reload, a tab's
close button under the pointer, Settings' close button and the address row's menu. Run them on every desktop before
a build goes out. The control file's presses (`press-tab`, `press-folder`, `press-space-header`, `permission`,
`password`, `dialog-press`, `page-note-press`, `whats-new-press`) click their control with the window's own mouse
events, as `openarc ui click` does: a control that is covered or deaf fails its step. They say nothing about what the
system does with a pointer (focus, the title bar, a page's own window over the interface); that is these steps' part.

Judge how a pop-up looks (the command bar, a tooltip, a menu) from a capture of the screen
(`windows_check.ps1 screen-shot`). `shot` and `capture` draw each window by itself: they show neither the system's
frame and shadow around a pop-up nor what lies under its clear parts.

On 2026-12-19, Debug builds of `30a9d738a`, the scenario in English:

| Platform | Runtime | Input | Person steps | Whole scenario | Notes |
| --- | --- | --- | --- | --- | --- |
| Windows 11 x86_64 | Native GPUI, Chrome | System pointer and keyboard | 32 of 32 | 354 of 360, clean exit | Two failures need the Korean input method, which the laptop lacks (`ladybird-ime-composing`, `-committed`). `find-matches`, `ime-devtools-composing`, `-committed` and `ladybird-blocker` failed in the long run and passed alone and after the pointer steps; the run before failed `import-sealed-cookie` the same way |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb | X server pointer and keyboard | 28 of 28 | 347 of 347 | No window manager on Xvfb: the two window drags and Settings' close button are left out there |
| macOS 26.7.1 arm64 | Native AppKit and GPUI, Chrome | Background accessibility presses | 13 side-by-side steps, 0.0 to 1.6 % apart (`ec639c99e`) | `./build.sh test` passed | Pointer steps (`parity.py --pointer`) not run |

On the same day, Debug builds of `a8a200100` on GPUI `ae352876787d` ([gpui-updates.md](gpui-updates.md)), the
scenario in English:

| Platform | Runtime | Input | Person steps | Whole scenario | Notes |
| --- | --- | --- | --- | --- | --- |
| Windows 11 x86_64 | Native GPUI, Chrome | System pointer and keyboard | 32 of 32 | 356 of 360, clean exit | The two Korean input method steps as above. `find-matches` and `ladybird-context-menu` failed in the long run and passed alone |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb | X server pointer and keyboard | 28 of 28 | 347 of 347 | As above |
| macOS 26.7.1 arm64 | Native GPUI, Chrome | None | Not run | `./build.sh build` without warnings; `./build.sh test` and `script/gpui_shell.sh test` passed | Build-only: patch `0051` changes Windows code alone |

Before patch `0051` this GPUI failed `person-site-controls-button-closes` and `person-hover` on Windows: a window's
bounds had become its visible frame's, so the popover stood a title bar higher, over its own button.

The pointer found, on Windows, what the scenario's own presses had passed: the first build failed the sidebar's
button (the press started a window move); a tooltip showing as the window closed kept the app running without a
window; the command bar's window had the system's frame around the panel, black, and a shadow box 40 pt from it; a
drag of the toolbar now and then moved no window.

A title renamed in its row while ⌘S hides the sidebar: on the Mac the GPUI window then took no shortcut and no menu
command until a click, as the keyboard stayed with the field that had left the window. `rename-open`,
`rename-sidebar-hide` and `rename-sidebar-show` in `checks.py` play it with the system's Ctrl+S on Windows and
Linux, where they passed before the fix too; `rename-hide-open`, `rename-hide` and `rename-hide-show` in `parity.py`
play it on the Mac beside AppKit (0.0 to 0.1 % apart after the fix, 17 % before).

By hand with the system's pointer on Windows, the same builds: the welcome window moved by its background and closed
from its button; Show Bookmarks Bar applied at once; the app icon changed on both windows; Ctrl+Shift+S saved a
page through the system's dialog; the first window kept its place over three launches; tabs left for another kept
their size; in Russian the command bar and the tooltips read whole. Not run: the installer and an update's relaunch,
the notice that another browser became the default, sign-in on an installed build. No emulated runs.

## Panels over the page

`checks.py`'s `floating-*` steps float the hidden sidebar out (Reveal Current Tab) and the chat's preview (the
control file's `chat-preview`) over a dark page, a light one and a Space's theme, without the pointer, and look at a
picture of the screen: outside each panel's rounded border its four corners must show what the window shows beside
them, and the panel just inside its edge the window's margin, as the docked sidebar lies on it
(`floating_panel_problems`; the control file's `over-pages` gives each panel's place and corner radius). On Windows
the picture is the screen's (`screen-shot`) while nobody uses the laptop and no other app's window stays over the
shell's, else `PrintWindow`'s, which draws the same backdrop under the window's clear parts. In a light window over
light Mica a square fill is within the comparison's tolerance: there the steps tell the fault only in the Space with
a theme.

On 2026-12-19, Debug builds of `8842611ba` on GPUI `ae352876787d` with patch `0052`, the scenario in English:

| Platform | Runtime | Floating steps | Person steps | Notes |
| --- | --- | --- | --- | --- |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, a dark window over Mica | 9 of 9 | 32 of 32, with `window` 42 of 42, clean exit | The run before it failed `person-forward-button` alone (41 of 42). On `66ac5feee`, the steps without the fix, the dark and the light picture steps failed (the theme's was not run there): the corners and the panels were (0, 0, 0) beside the window's (32, 32, 32). An Easel's page corners, black before, show Mica (`easel-new`). The zoom note's corners show the page (`PrintWindow`). In the Space with a theme the floating sidebar's background is the docked one's, pixel for pixel at five places |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, a light opaque window | 9 of 9 | 28 of 28, with `window` 38 of 38 | No window manager on Xvfb: the two window drags and Settings' close button are left out there. By hand under KWin with its blur on Xvfb, a picture window behind: both panels show the blur with the window's tint, and `floating_panel_problems` finds nothing in the picture, with and without a Space's theme |
| macOS 26.7.1 arm64 | Native AppKit and GPUI, Chrome | Not run: the Mac's driver has no such step | Not run (`parity.py --pointer`) | 11 side-by-side steps 0.0 to 0.1 % apart (`window`, `sidebar-hide`, `sidebar-show`, `reveal-hidden`, `reveal-tab`, `reveal-pinned`, `window-blurred`, `-hidden`, `-floating`, `-pinned`, `window-solid`); `./build.sh build` without warnings, `./build.sh test` and `script/gpui_shell.sh test` (613) passed |

Not run: the 5-Second Preview's card, whose hole changed with the zoom note's; a Windows window without Mica (the
opaque path ran on Linux); a light window over Mica; the whole scenario. No emulated runs.

## Mica taken from the window, 2026-12-28

A Windows 11 user's picture showed the window behind OpenArc, sharp, through the sidebar and the title strip. The same
picture comes on the build before the fix once the window's backdrop type (`DWMWA_SYSTEMBACKDROP_TYPE`) is set to auto
or none from outside, as a program that restyles windows does. What took it on the user's computer is not known.
The build is `6414a18fd` with the fix, Debug.

| Platform | Runtime | Result | Notes |
| --- | --- | --- | --- |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome | `--lost-backdrop` 4 of 4; `window` and 9 `floating-*` 10 of 10; 14 steps that failed before, with `window`, 15 of 15 | A checkerboard window stood behind: taken once, Mica is back; taken twice, the sidebar is solid. The whole scenario in four lanes ran on the fix's first version, which went solid at once: the failed steps passed alone on the final one, but the scenario was not repeated. `floating-panels-*` failed there twice; the cause was not found |
| Ubuntu on WSL2 x86_64 | Native GPUI, Chrome on Xvfb | `window` and 9 `floating-*`: 10 of 10 | No Mica: only the shared drawing is checked |
| macOS arm64 | Native GPUI, Chrome | `build.sh build`, `build.sh test` and the shell's tests passed | No scenario: the check never reports a loss there |

Not checked: a high contrast theme, the energy saver, Windows on ARM, and a system that keeps the type but draws nothing.

## Release 0.6.13 (65), 2026-12-30

Release commit `8ed769e80`, Chromium 160.0.8195.45. The Mac's checks ran on the Release build, the scenarios on Debug
builds of the same commit.

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Chrome engine | `smoke_test.sh` | 34 passed, `theme` and `plugins` only when run again with a fresh identity, as in 0.6.12. `notification-after-site-permission` timed out, then gave the same warning as in 0.6.12 |
| macOS 26.7.1 arm64, WebKit | `smoke_test.sh --engine webkit` | 25 passed, 1 warning (`passkeys`: the copy is signed without the group they need) |
| Windows 11 x86_64 | `windows_check.py`, four lanes | Every step, 8 of them only when played again in one copy. Four chat steps failed on a damaged copy of pi left by an earlier check and passed with a fresh one. `toolbar-back-and-forward-buttons-navigate` pressed Back before the button was on; the journey now waits for it |
| Ubuntu 22.04 on WSL2, X11 (Xvfb) | `linux_check.py`, four lanes | Every step, 3 of them only when played again |
| Ubuntu 22.04 on WSL2, Wayland | `linux_wayland_extensions_check.py` | Passed |

Not run: Ladybird's steps, the `person-j-` journeys, the Intel build on an Intel Mac, Windows on ARM. The installers and
packages themselves were not installed; the Windows installers' signatures were checked on Windows 11, the Mac apps' with
Gatekeeper and `stapler`.

## Release 0.6.12 (63), 2026-12-29

Release commit `85a9ee910`, Chromium 160.0.8195.45. The Mac's checks ran on the Release build, the scenarios on Debug
builds of the same commit.

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Chrome engine | `smoke_test.sh` | 32 passed. `notification-after-site-permission` and `no-notification-request-at-launch` gave warnings, the first the same as in 0.6.9. `theme` and `plugins` passed only when run again: the app's "Notifications are off" alert had stayed open under a load of 200 |
| macOS 26.7.1 arm64, WebKit | `smoke_test.sh --engine webkit` | 24 passed, 2 warnings, 8 skipped as Chromium's |
| Windows 11 x86_64 | `windows_check.py`, four lanes | 539 of 540, 21 of them only when played again in one copy: a system window had kept the keyboard from the shell. `shutdown` failed once, when one lane's shell had not left after 8 s; three more runs with the same last steps ended by themselves |
| Ubuntu 22.04 on WSL2, X11 (Xvfb) | `linux_check.py`, four lanes | Every step, 4 of them only when played again |

Not run: Ladybird's steps, the `person-j-` journeys, the Intel build on an Intel Mac, Windows on ARM. The installers and
packages themselves were not installed; the Windows installers' signatures were checked on Windows 11, the Mac apps' with
Gatekeeper and `stapler`.

## Tabs along the top, 2026-12-28

Debug builds of the GPUI shell with the Chrome engine, native x86_64 runs.

| System | Mode | Result |
| --- | --- | --- |
| Windows 11 | `windows_check.py`: the three `tabs-along-top-*` journeys as `j-` and `person-j-`, `person-top-tabs-*` and the other `person-*` steps | 48 of 48; `j-tabs-along-top-drag-and-pin` only when played again in one copy, as side by side the hover was lost |
| Ubuntu 22.04 on WSL2, X11 (Xvfb) | `linux_check.py`, the same steps but the four that move the window or open its menu, which are Windows' | 34 of 34 |
| Ubuntu 22.04 on WSL2, GNOME 42 on Wayland, headless | By hand: the welcome, Settings ▸ Appearance, clicks, drags, pinning, closing, both widths, All Tabs, moving and maximizing the window | Passed |
| Windows 11, 150 % | By hand, the same and full screen (F11) | Passed |

Fixed on the way:

- The bar's free room did not move the window on Windows and Linux, the app's menu button did not open, and with many
  tabs no free room was left on any system.
- On GNOME 42 the window never became active, so nothing in it had a hover state or a tooltip. Mutter sends the
  keyboard's modifiers before its `enter`; `ThirdParty/gpui/patches/0082-wayland-focus-after-modifiers.patch`.
- On Linux site icons from servers that refuse a request without a User-Agent (Wikipedia) stayed blank.
- On Windows a tooltip could flash the system's square shadow for a frame as it opened: the window showed before its
  frame was taken off. It is cloaked until then (`clear_popup_frame`).

Not run: full screen by hand on Linux; arm64 builds.

## Touchpad gestures

A script cannot make a precision touchpad's scroll on Windows, so `checks.py`'s `gesture-*` steps play each
platform's scroll events into the window through the control file (`gesture`, `trace`; [gpui-shell.md](gpui-shell.md),
**Trackpad gestures**): the swipe into the Library and back in Windows' order (the end as the fingers lift, then
inertia and nothing after it) and in the Mac's, slowly all the way with no inertia, held part of the way, pushed back
out past where it began, a new touch during the inertia, a wheel, moves without phases, the swipe between Spaces, a
list pulled past its end, and Spaces that take the whole window. `window`'s state tells whether anything a gesture
began is still under way, and a trace tells, frame by frame, how far the page's own window stood from where the
frame laid the page out. `linux_check.py` and `windows_check.py` play them in the scenario,
`script/gpui_shell/mac_gestures.py` on the Mac's GPUI copy in the background. Run them on every desktop after a
change to the swipes, the pager, the lists' elastic edges or the page's place.

On 2026-12-19, Debug builds. Before the fixes (`ad7e6147c`, the steps alone) on Linux, 2 of 26 passed:

| Step | Before | After |
| --- | --- | --- |
| A quick swipe in, Windows' order (`gesture-open`) | The inertia began a swipe back of no distance: the spring drew 2 frames, then the Library stood all the way in. In both frames the page's window stood at 228 pt, the wide place, 65 and 67 pt from where the frame laid it out. The swipe stayed, released | 54 frames, 38 of them the spring's; the page never more than 0.5 pt (a device pixel's rounding) from its place |
| A quick swipe back (`gesture-close`) | The Library moved from under the pointer after 5 moves and the swipe waited 0.3 s for its fallback; for the 17 frames of the spring the page stood at its end place, up to 135 pt from where the frame laid it out (9 frames more than 1.5 pt) | 34 frames, 25 the spring's, none more than 0.5 pt apart |
| Slowly all the way in (`gesture-slow-open`) | The sidebar left the frame under the fingers and the swipe never ended: the Library stood all the way in with no section, and no later swipe, step or Library command of the run moved it | The Library opens on its section; 64 frames, none apart, the page at two widths over the motion (the layout gave it a new one each frame under the fingers, as the Mac's shell still does: 54 in the same swipe) |
| Every later step | Failed on the swipe left standing | Passed |

After the fixes (`e24406120`), the steps `window`, `downloads`, the four `library-*`, 28 `gesture-*`, 9 `floating-*` and
the `person-*`:

| Platform | Runtime | Steps | Page apart from its place, worst | Notes |
| --- | --- | --- | --- | --- |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, X server pointer | `window`, `downloads`, 4 `library-*`, 9 `floating-*`, 28 `person-*`: 43 of 43; `gesture-*` 28 of 28 | 0.5 pt over 9 traced motions | The first run failed the three `gesture-list-*`: `gesture-recorded` before them played a short quick swipe, which turned the page as one does. Its swipe now ends where it began; the gesture steps passed in a run of their own |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, a background window | `window`, `downloads`, 4 `library-*`, 9 `floating-*`: 15 of 15; `gesture-*` 28 of 28; `person-*` not judged | 0.4 pt over 9 traced motions | The first run failed `gesture-phaseless` and the three steps after it: its swipe was short enough to count as slow where the played events come 30 ms apart (Windows' timer). It now passes half the Library's width; the gesture steps passed in a run of their own. `person-*`: 14 of 32, the 18 that press with the system's pointer did nothing, and the run ended with Settings left open. An elevated window of the laptop's uninstaller tool (IObit's Uninstaller Monitor, up after the test install below was removed) stood in front, and Windows discards input a program without its rights injects while it does: no input reached the system for an hour, the steps' clicks included |
| macOS 26.7.1 arm64 | Native GPUI, Chrome, a background copy | `gesture-*` 28 of 28 (`mac_gestures.py`) | Not measured: the compositor places the page's view | Side by side with AppKit, `window`, `library-open`, `library-spaces`, `library-closed`, `library-swipe-open` and `library-swipe-close` 0.1 to 0.5 % apart. `./build.sh build` without warnings, `./build.sh test`, `script/gpui_shell.sh test` (629) and `script/gpui_vendor.sh --check` (0 of 52 fail) passed |

The Mac's steps found a hang the others had not: View Downloads sent on to a background window that left it
unhandled came back to be sent again without end (`windows::install_command_fallbacks`).

The optimized Windows build (a test install, 240 Hz panel, `a9bea09ea`'s shell), with a page shown: the Library's
spring by a command drew 80 frames in 328 ms, 4.0 ms a frame (5 at the 90th percentile, 11 at worst, the wide
Spaces Library the same), and the page's own window stood within 0.4 pt of its place in every one of them, at two
widths over the motion: the wider one while it moved and its own at the end. The Debug copy of the checks, a
window behind the others, draws a frame of the same spring every 18 to 32 ms and every 35 to 64 ms with five Space
cards, and the swipe between Spaces, where no page moves, the same: do not judge the swipe's smoothness from it.

What the played events do not tell, and a real touchpad has to: how Direct Manipulation's deltas and the length of
its inertia compare with the Mac's, on which the swipe's distances (half the fingers' travel, 417 pt for the
Library) were set; whether the fingers' part of a swipe keeps the panel's frame rate, since GPUI takes Direct
Manipulation's events once a frame, as it draws; and how the compositor shows a frame of the window and the move
of the page's window made for it, which the trace reads from the system right after the frame and cannot see on
the screen. The control file's `gesture-record` keeps a real swipe's events as steps of `gesture`: start a copy,
`gesture-record start`, swipe, `gesture-record`, and the answer both tells what the touchpad sent and plays it
again. On the Mac the posted swipe of `library-swipe-close` stops reaching the GPUI window once the page lies under
its point: a posted scroll goes to the view under it, where a trackpad's stays with the view its gesture began on,
and the swipe then ends by its 0.3 s fallback. Linux has no touchpad swipes at all: X11 scrolls in lines, as a
wheel.

## The app icon on Windows

Settings ▸ Appearance ▸ App Icon's choice on a test install beside the real one (`script/release_windows.sh --app-id
OpenArcInstallTest`, optimized, Windows 11 at 150 %), started in the background and driven through the control
file's `app-icon`, the taskbar judged from pictures of the screen. What Windows 11 shows where
([gpui-shell.md](gpui-shell.md), **Symbols and pictures**):

| Tried, with the app running | The taskbar's button |
| --- | --- |
| The window's icon (`WM_SETICON`, the class's icons) | Unchanged |
| The Start menu shortcut's icon alone, with `SHCNE_UPDATEITEM` | Unchanged |
| The windows' relaunch icon alone, with no shortcut | Unchanged |
| Either, then `SHCNE_ASSOCCHANGED` | Unchanged |
| The app started again, shortcut and relaunch icon alike | The new icon |
| Started again with the shortcut on the program's icon and the relaunch icon another | The shortcut's |
| Started again with no shortcut | The relaunch icon |
| The windows taken off the taskbar and put back (`ITaskbarList`) 7 s after the shortcut changed | The new icon |
| The same 0.5 to 2.5 s after the shortcut changed | The new icon in 5 of 13 tries; the old one in every first change after a start (6 of 6) and in 2 of 7 later ones |

With the fix, on 2026-12-19:

| Check | Result |
| --- | --- |
| An icon chosen in the running app | The taskbar's button shows it 9 s later at the latest (at once when the shell had read the shortcut again), the Start menu's entry (`shell:AppsFolder`) too, the shortcut names `App Icons\<name>.ico` in the profile |
| The standard icon chosen | The shortcut names the program again, the button and the entry show its icon |
| The app quit and started | The button shows the chosen icon from the start |
| The installer run as an update (`/S /UPDATE`) | The shortcut keeps the chosen icon |
| The installer run again as a new install | The shortcut has the program's icon; the next launch gives it the chosen one, and the button shows it |
| The uninstaller | The shortcut, the folder and the registry entries are gone; the profile with `App Icons` stays, as a silent uninstall keeps it |

Not checked: a button pinned to the taskbar (pinning cannot be scripted, and the laptop's own pins were left
alone; the code gives a pin's shortcut the icon as it does the Start menu's), Alt+Tab and the Start menu as drawn
(both need the person's keys; Alt+Tab shows the window's own icon, which the choice already set before this
change), Windows 10. Three of about a dozen background starts of the test install (`--no-activate`) showed its
button active or flashing a few seconds after the start, with and without this change, two of them with nobody at
the laptop: the app or the system brought it forward; not looked into.

## The branches together

On 2026-12-19, builds of `5f4acff56` (the floating panels, the touchpad's lift on Windows, the join of a device to an
account, the Library's Space cards and its swipe, a sidebar row's tooltip), the scenario in English:

| Platform | Runtime | Input | Steps | Notes |
| --- | --- | --- | --- | --- |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, Debug | System pointer and keyboard | `window`, 32 `person-*`, 9 `floating-*`, 4 `rename-*`: 46 of 46; `library-spaces` and `library-left` passed | `library-closed` and `library-open` were played alone, out of the scenario's order, and failed for that; a touchpad's gestures cannot be played without one |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, Debug | X server pointer and keyboard | `window`, 28 `person-*`, 9 `floating-*`, 4 `rename-*`: 42 of 42; `library-spaces` and `library-left` passed | The same two Library steps out of order |
| macOS 26.7.1 arm64 | Native AppKit, Chrome, signed arm64 Release | Agent CLI on an isolated copy | `script/smoke_test.sh`: 31 of 31 | `./build.sh local-release`: no warnings, tests passed; `script/gpui_shell.sh test` 623 and `script/rust_core.sh test` 570 passed |

The optimized Windows installer of the same commit was installed over a per-user install and started; nothing was
pressed in it. Not run: the whole scenario on either desktop, the Mac's pointer steps, a first sign-in to an account
on a built app.

Later the same day, builds of `c66163bb1` (the above with the chat's preview, headless mode, a folder's open state
synced, the touchpad's gestures and the app icon on Windows):

| Platform | Runtime | Input | Steps | Notes |
| --- | --- | --- | --- | --- |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, Debug | X server pointer and keyboard, gestures through the control file | `window`, `downloads`, 4 `library-*`, 9 `floating-*`, 4 `rename-*`, 38 `person-*`, 28 `gesture-*`: 85 of 85 | The chat panel's Show Chat and Hide Chat tooltips show the keys in caps |
| macOS 26.7.1 arm64 | Native AppKit and native GPUI, Chrome, Debug, isolated copies on a local sync server built from this commit | Agent CLI, the control file, accessibility presses | A folder made in the GPUI copy reached the AppKit copy in 18 s; closed in one, it closed in the other and on the server in 10 s, and opened again the other way in 10 s; 40 s later nothing had changed and both queues were empty | `parity.py`'s `sync` step with a probe after its sign-in; not a step of the scenario |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, optimized installer | None | Installed over the owner's and started | The `person-*` steps were not played: the owner was at the laptop |

`./build.sh local-release`: no warnings, tests passed on the second run (the first failed in the Debug tests while
the Windows release compiled beside it; `./build.sh test` alone passed in between); `script/gpui_shell.sh test` 645 and
`script/rust_core.sh test` 589 passed. The server of this commit runs in production since this day: migration 015 was
tried on a copy of the production database first.

For the releases of that night, stable 0.5.14 (36) on the Mac (`2951c02ef`) and beta 0.5.15 (37) on Windows and
Linux (`ef2a9e573`, the same code and the check steps for the chat panel's tooltip):

| Platform | Runtime | Input | Steps | Notes |
| --- | --- | --- | --- | --- |
| macOS 26.7.1 arm64 | Native AppKit, Chrome, universal Release | Agent CLI on an isolated copy | `script/smoke_test.sh`: 29 passed, 2 passed with notes, of 31 | `./build.sh build --release` without warnings; `./build.sh test` passed on the commit before the version change |
| macOS 26.7.1 arm64 | Native AppKit and native GPUI, Chrome, Debug, isolated copies | System pointer | A press in the middle of the chat's preview and on its New Chat button left it a preview in both; Show Chat kept it, and hid it on the second press | By hand from `parity.py`'s `chat-button` step |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, Debug | X server pointer and keyboard | The 14 `person-chat-*` steps: 14 of 14 | With the press inside the preview and the tooltip that goes with the panel |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, Debug | System pointer and keyboard | The chat steps alone: 12 of 12 twice and, after `person-page` and `person-toolbar-shown`, 14 of 14. The whole set (`window`, `downloads`, `library-*`, `floating-*`, `rename-*`, `person-*`): 58 of 62, then 55 of 63 | In both whole runs the pointer's presses stopped reaching the shell part of the way through, at different steps (the state went on naming a sidebar row the pointer had left, a menu did not open, and the second run could not confirm its own window's close): the laptop was in use between the runs. The failing steps passed when played again alone; the whole set has not passed in one run on this build |

The Windows installers and the Linux packages of 0.5.15 (37) were built and published without being installed and
started by a check; the feeds, the package repositories and the download links answered with build 37.

For the sync fixes the shell's scenarios found, the question before a close or Quit that would lose a session, and
the Mac engine layer rebuilt for popups without an opener and Chrome's dialogs (`72f235068`, 2026-12-20):

| Platform | Runtime | Input | Steps | Notes |
| --- | --- | --- | --- | --- |
| macOS 26.7.1 arm64 | Native AppKit, Chrome (layer `584638dcef3e798f`, universal), Debug | Agent CLI on an isolated copy | `script/smoke_test.sh`: 29 passed, 2 passed with notes, of 31 | `./build.sh build` without warnings; `./build.sh test` passed |
| macOS 26.7.1 arm64 | Native GPUI, Chrome, Debug, isolated copy in the background | Control file and accessibility presses | With saves refused: Close Window asked, Cancel kept the window, Retry asked again, Close Without Saving closed it; Quit asked after its own warning | By hand from `parity.py`'s `window` step; the sheet after Quit's warning was answered but not pictured |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, Debug | X server pointer and keyboard, control file | `window`, `downloads`, `library-*`, `gesture-*`, `floating-*`, `rename-*`, `person-*`, `unsaved-*`: 98 of 98 | By hand with a trigger that makes the store refuse writes: Close Without Saving ended the shell with the stored session unchanged; Retry asked again while the store refused, then saved and closed |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, Debug | System pointer and keyboard, control file | The same set: 102 of 102 in one run | The engine there was not rebuilt: its layer already keeps such popups |
| Linux build host | The shell's session, storage, sync host and transport; the Swift transport, coordinator and store on the Mac | Real HTTP to the server and PostgreSQL | `script/test_shell_sync.sh`: 19 of 19 scenarios; `script/test_swift_sync.sh`: 36 of 36 | Server of the same commit |

## The chat's preview

On 2026-12-19, builds of `948ff950b` (the chat's preview goes with the pointer, its inner edge resizes it, its Show
Chat button takes its press alone), the scenario in English. The ten `person-chat-preview-*` steps rest the pointer on
the window's edge, press the upper part of the preview's Show Chat button, drag its inner edge and leave for the page:

| Platform | Runtime | Input | Steps | Notes |
| --- | --- | --- | --- | --- |
| Windows 11 x86_64, 150 % | Native GPUI, Chrome, Debug | System pointer and keyboard | 10 of 10 | Without the two fixes 4 of 10: the press kept the preview a preview, and nothing let it go over the page. The whole `person-*` set gave 55 of 56 and 41 of 43 in two runs, a different step each time (`person-copy-url`; `person-command-bar-typed` and the step after it), while another check's app shared the desktop: to be played again alone |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, Debug | X server pointer and keyboard | 10 of 10; `window`, 38 `person-*`, 9 `floating-*`, 4 `rename-*`: 52 of 52 | |
| macOS 26.7.1 arm64 | Native AppKit and native GPUI, Chrome, Debug, isolated copies | System pointer | Reveal, hover and two presses of Show Chat, the edge dragged 80 pt out and back, leaving for the page: as expected in both | Played by hand from `parity.py`'s `chat-button` step, not a step of the scenario. Before the fix the GPUI copy's preview left at once on a second display: the pointer was counted from the first screen and the window from its own |

`./build.sh local-release`: no warnings, tests passed; `script/gpui_shell.sh test` 624 passed. The signed arm64 app and
the optimized Windows installer of this commit were installed over the owner's and started; a tab was opened,
reloaded and closed in the Mac's.

## Headless mode

[Headless mode](headless.md) has a scenario of its own, `script/gpui_shell/linux_headless_check.py`: no window is
looked at, so its steps are the `openarc` commands' answers and what the run left on the host. Its report is
`report.json` with the page's picture in `~/Library/Caches/OpenArcParity/linux-headless`.

On 2026-12-19, a build of `43a93618f`:

| Platform | Runtime | Input | Steps | Notes |
| --- | --- | --- | --- | --- |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on an Xvfb of the app's own, Debug, from a shell without a display | The `openarc` command line | 23 of 23: `serve` and its display, the agent commands, a download, a saved sign-in filled, a restart, the service under systemd, an account of two profiles on a sync server of the run's own | The same copy then runs as the host's service: example.com and a React app opened, typed into and captured; a cookie kept over a restart |
| Ubuntu 22.04 x86_64 on WSL2 | Native GPUI, Chrome on Xvfb, Debug | X server pointer and keyboard | `window`, 38 `person-*`: 39 of 39 | The window is unchanged by the mode; the four `person-*` steps that need a window manager or Windows are not in this platform's scenario |

Not run: a headless start from a published AppImage, .deb or .rpm and an update of one; another distribution;
a sign-in to a real account; a start at boot after the host restarts; Windows and macOS, where `serve` only says
the mode is Linux's. On the Mac the same commit built without warnings (`./build.sh build`) and passed
`./build.sh test`, `script/gpui_shell.sh test` (639) and `script/rust_core.sh test` (571).

## Ladybird 2026.51.1, OpenArc 0.5.15 (38)

On 2026-12-21, macOS 26.7.1, native arm64 AppKit, Debug executable SHA-256 starting with `65e31b4f3`.
The local matrix under `~/Library/Caches/OpenArcBuild/release-38` retains each attempt.

| Engine | Passed | Warnings | Failed | Skipped |
| --- | ---: | ---: | ---: | --- |
| Ladybird | 24 | 1 | 0 | 6. Chromium extensions (two), request blocking, Cast, screen sharing and translation |
| Chrome | 29 | 2 | 0 | 0 |
| WebKit | 22 | 2 | 0 | 7. The same six capabilities and site notifications |

No launch prompt appeared. An existing macOS decision or an unavailable site prompt left that check inconclusive.
The re-signed copy lacked the passkey access group on Chrome and WebKit. Background runs omitted the foreground
plugin menu and Settings edits. Earlier attempts exposed an open framework directory counted as loaded, an agent
report taken before mouse release, WebKit's notification denial and a script running in the initial blank document.
Chrome translation timed out once and passed on repeat.

The signed arm64 Full app on Ladybird loaded a news page, scrolled, took text on a sign-in page, played video,
downloaded the expected file, opened Print, delivered Copy and Cut to the page and returned a menu selection.
The Intel engine was built on Apple silicon. No native Intel Mac, other macOS versions, Windows or Linux were
exercised in this Mac update.

## Chat with pi 1.11.0, OpenArc 0.5.15 (39)

On 2026-12-22, each native Debug build ran with Chrome and a local stand-in for the model.
The build IDs below start each executable's SHA-256. Reports, screenshots and the generated matrix
are in `~/Library/Caches/OpenArcBuild/release-39`.

| Platform | Interface and build | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64 | AppKit, `458287517` | The isolated copy opened a background tab, showed the chart, ran a command after Allow and listed windows after Allow in This Chat. Chrome smoke passed 29 checks and reported two warnings. |
| Ubuntu 22.04 x86_64 on WSL2 | GPUI on Xvfb, `0579b4b40` | All 10 chat steps passed, including archive installation and the Bash permission prompt. |
| Windows 11 x86_64 | GPUI on the desktop, `58296db0e` | All 10 chat steps passed with PowerShell selected for the test profile. |

The Mac copy had a prior notification decision and lacked the passkey access group after re-signing.
The background run omitted the foreground plugin menu and Settings edits. The Mac used the staged archive.
Windows and Linux used the sign-in page with a simulated callback. No personal account was used.
The RPC check reopened a 1.10.0 conversation on 1.11.0 and continued it. No emulated runs.
The Intel Mac slice is build-only. No native Intel Mac or ARM Windows or Linux host was available for these checks.

### GPUI as the only Mac interface

On 2026-12-20, the application at `71f2deb8b` ran the following native checks. Each Mac run in this table used
a background copy with its own identifier and profile.

| Host | Debug runtime | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64 | Chrome | 28 passed, 3 warnings. Agent sessions and print preview passed three consecutive times. |
| macOS 26.7.1 arm64 | WebKit | 21 passed, 3 warnings, 7 skipped. No Chromium loaded. |
| macOS 26.7.1 arm64 | Ladybird | 23 passed, 2 warnings, 6 skipped. No Chromium loaded. |
| Ubuntu 22.04.5 x86_64 on WSL, Xvfb | Chrome | 122 of 122 passed. |
| Windows 11 build 26300 x86_64 | Chrome | 126 of 126 passed. |

The Mac warnings concern notification permission and the plugin shortcut in a background copy, plus passkeys on
Chrome and WebKit in a re-signed copy. The engine skips cover extensions, the built-in blocker, Cast, screen sharing
and translation, plus site notification permission on WebKit. The desktop runs included the window, downloads,
Library, gestures, floating windows, rename, user input, unsaved sessions and agent tab ownership. The Mac, Linux
and Windows screenshots show the Agents section after ordinary temporary tabs.

The Mac reference run covered 684 steps in ordered groups. On the initial build, 553 steps completed in the
background. The other 130 needed a pointer or an active window. One more step, `split-renamed`, needed the
dialog that `split-rename` opens. The clipboard guard stayed on during replays. The display guard recorded
five attention requests, three immediate deactivations and one floating window placement in the background run.

All 130 interactive steps and the dependent rename ran with an isolated profile on a virtual display.
The combined report covers 684 steps with no skips. The foreground runs logged display guard interventions
for two external URL drags and three attention requests during sharing. Both drops reached their destinations.
The sharing test copied distinct Space and folder links, showed Open Link for each and added the shared folder.

Of the 130 interactive steps, 59 used the initial build, 33 used `3bcddff93` and 38 used `88e20c009`.
At `3bcddff93` the folder accepted a dragged tab. At `88e20c009` the same drop still worked. Dragging the
empty part of the Spaces dock moved the window by the requested (+50, −30) points. The Space buttons
retained their own menu. The report records the source group for each step and the library UUID for each
group. Of the 130 steps, 109 included an image with no previous reference. The captures serve as baselines
for later comparisons.

The signed arm64 Full build 0.5.15 (37) at `88e20c009` passed four local checks in an isolated copy.
They covered architecture, Chromium renderers, page navigation and background launch. A second tab loaded,
reloaded and disappeared from the tab list after closing. The GPUI workspace passed all 731 tests.

### Issue reports and protected playback

On 2026-12-20 the signed Full build 0.5.15 (37) at `a701e7409` ran in isolated copies on macOS 26.7.1
arm64. Each run checked architecture, engine processes, navigation with JavaScript, history, adaptive
dark mode and background launch.

| Native engine | Passed | Warnings | Failures | Skipped |
| --- | ---: | ---: | ---: | ---: |
| Chromium | 6 | 0 | 0 | 0 |
| WebKit | 6 | 0 | 0 | 0 |
| Ladybird | 6 | 0 | 0 | 0 |

WebKit and Ladybird loaded no Chromium processes. No emulated or build-only desktop runs were included.

In a separate isolated Mac session, the native video layer played a local H.264 clip. Invalid test
initialization data triggered a retry in WebKit and the next visit remembered the choice. The two
fixed engine choices were checked separately. These checks used no commercial streaming licenses.

A report opened from search went through the local API to a test SMTP server. After a temporary
rejection the retry preserved the attachment. Disabling diagnostics sent only the description.
A private window had no diagnostic log. No report went to a live mailbox.

### Mac command coverage, early dark mode and diagnostics

On 2026-12-20, the signed Full build 0.5.15 (37) at `dcbc65cd4` passed six checks per engine on
macOS 26.7.1 arm64, built with Xcode 27.2. Chromium, WebKit and Ladybird each passed architecture,
engine processes, navigation with JavaScript, history, adaptive dark mode and background launch.
There were no warnings, failures or skips. WebKit and Ladybird started no Chromium processes.

The WebKit fixture held the load open while checking the main document and a child frame.
Both were dark at the interactive stage and after load. A separate check switched the setting
off and on in both frames. The command catalog matched all 126 Mac identifiers. The handler test
covers every enabled command. Find and Replace remains a disabled entry.

In an isolated Debug copy, a saved test capture offered its source URL, sharing, deletion and
Reveal in Finder. Copy and Open used the original URL. Cancel kept the file, confirming deletion
removed both file and index entry, and an unindexed image offered only Reveal. No file was shared.
With page creation deliberately suppressed in a test build, Retry reopened the same tab after
the failure was lifted. The final builds contain no failure injection.

In the build with the report switch (`8e63935d1`), searching for `bug` opened the shared alert.
The local HTTP receiver rejected a first submission and received the same report on retry.
Switching diagnostics off sent only the description. A private window had no switch, sent only
the description and added no events to the log. The regular window wrote a single session file.
The UI showed no log text. No request reached the live support service.

The GPUI suite passed 742 tests on macOS. Linux x86_64 on WSL passed a build-only check of
`openarc-shell`. No emulated run or Windows retest was part of these checks.

The signed Full build with the switch passed the same six WebKit checks again on macOS arm64.

### Session attachments and Mac panel commands

On 2026-12-20, the Mac build through `fb814d388` passed Debug build and tests and Full release
signing. All 745 GPUI tests passed on arm64. The signed build passed all six WebKit checks above
without loading Chromium. Linux x86_64 passed a build-only check under WSL. Windows and emulated
builds were not run for this change.

The isolated Chromium copy used a local HTTP fixture, a dedicated pasteboard and a separate display.
In both Peek and the small window, physical key equivalents navigated back and forward between two
pages, reloaded normally and ignoring cache, and moved the find result from 1/3 to 2/3 and back.
Peek showed the source in its card and opened print preview. The small window opened Save Page As
with the page title. Nothing was printed or saved. Chromium did not create a separate history entry
for viewing the source of the same address. Navigation was verified with two distinct URLs.

A copied HEIC file became a picture on an Easel and a TIFF from the pasteboard appeared in a note.
With Data Detectors enabled, a secondary click inside a phone number offered the full number and
its registered application. No call was placed. The system hover treatment, date and address actions
and the Tidy Tabs error sound were not exercised live.

The issue form sent the current file as multipart data to the local receiver. It matched the open
session file on the first send and the retry after HTTP 503. With the switch off or in a private window
the body contained only the description. Replaying the browser request against the local server and
SMTP fixture preserved the attachment bytes. The API tests cover 10 MiB and one byte over the limit.
The deployed API passed health and empty-file rejection checks at both public hostnames.

### GPUI desktop follow-up, 2026-12-20

Chromium 160.0.8195.45. Each UI run used a separate test profile. The matrix below groups
targeted reruns with the first attempt. The raw reports and window captures stay local.

| Host | Mode | Checks and outcome |
| --- | --- | --- |
| macOS 26.7.1, arm64 | Native | Debug build and tests, Full release, 119 arm64 Mach-O files. 707 shell and 27 CLI/host tests passed. |
| Windows 11 build 26300, x64 | Native | 33/34 first pass. Opening Blue after the chat steps left Green selected once. Blue, its menu and View Page Source passed on retry. Restore, confirmation and cancellation passed. A separate run passed 8/8 video and display sharing checks and exited cleanly. |
| Ubuntu 22.04.5, x86_64, WSL, Xvfb | Native Linux, virtual X11 display | 714 shell and 31 CLI/host tests passed, including a confined REPL round trip. The UI runs passed 34/34, 11/11 and 12/12 in the final repeat. A GTK field received a dragged address. Notification replacement and dismissal used an isolated D-Bus session. |
| Windows ARM64 | Build only | Cross-built Chrome engine and GPUI shell. No native ARM64 Windows machine available. |

The Mac chat used a local provider. An inline graph resized to its content. Save exported the
original 412-byte HTML file without the preview observer. Video Viewer reported a page without
video. The account deletion dialog left local data cleanup unchecked. No account was deleted,
no microphone input was used and no profile was restored.

On both x64 desktops, the chat preview stayed unpinned after a click and resized from its edge.
The page, link, video and image menus and Picture in Picture controls ran against local pages.
Checking the DOM controls attribute failed on both hosts because Chromium keeps the user's
override separately. The revised test selects Show All Controls, then pauses and resumes playback
by clicking a video with no page click handler. The display picker had no default selection.
Cancel returned NotAllowedError. No screen or audio was shared.

No emulated run, physical Linux desktop, native Wayland or additional browser engine was tested
in this pass. Four Python motion checks require recordings that were unavailable.

The Windows keyboard runs initially opened system Print on Ctrl+P even with a page handler.
The print window blocked later input and kept the fixture alive at shutdown. A page that
reported physical key events saw A and the Ctrl modifier, but never P. After limiting the
native view's shortcut reservations, the x64 rerun passed 4/4 and closed normally. The page
handled Ctrl+P and Ctrl+S hid and reopened the sidebar. A refused key now fails the check even
when the expected state was already present. On macOS the same page with a Command handler
opened print preview in both the earlier AppKit build and the GPUI build. Nothing was printed.

### 2026-12-20 · Sidebar motion beside pinned chat

Chrome 160.0.8195.45, isolated profiles. Pin a new chat, then hide and show the
tab sidebar. The page and its toolbar must stop at the panel gap throughout
the transition. Check both sidebar positions, including intermediate frames.

| Host | Method | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, native | Debug, 1280 × 820 pt, ScreenCaptureKit at half size, local chat provider | Before the fix the page crossed into the chat by up to 206 pt. Resizing the renderer on each frame briefly exposed blank space. With a clipped wide view the edge beside chat was fixed in 384 frames across four clips (71–77 fps). |
| macOS 26.7.1 arm64, native | Isolated Full Release copy, shell SHA-256 prefix `3c599896c446` before re-signing | 419 frames (80–83 fps). At capture scale the page ended at x=410 with chat on the right and began at x=192 with chat on the left. Neither edge moved in either direction. Debug build and tests, Developer ID signing, deep signature verification and 708 shell tests passed. |
| Ubuntu 22.04 WSL x86_64, native Linux on Xvfb | Ctrl+S twice, pinned chat on the right, X11 geometry sampled during motion | Page and holder ended at x=1074 in all 400 records. 715 shell tests passed. On a second X11 display with Openbox the welcome showed OpenArc. Import and the small window also received that title until a page supplied its own. |

The thin gray lines in the screen-sharing test came from the full-viewport HTML
button. The plain page on the same build had no such border. No Windows, Wayland,
physical Linux display, emulation, other engine or extension panel run in this
focused check.

At the moving edge opposite the chat, some captures show the page one frame
ahead of the toolbar. This also occurred before the fix. Waiting for GPU
completion and explicitly flushing the layer transaction each failed to
eliminate it. Neither experiment is in the build.

### 2026-12-20 · First run, pinned tabs and X11 popups

Shell through `541dede6a`, Chromium 160.0.8195.45. The isolated profiles used separate
data directories. The interactive Linux preview used its own persistent profile.

| Host | Mode | Evidence |
| --- | --- | --- |
| macOS arm64 | Native, isolated copy | Debug and signed Full builds, 747 tests passed, 18 skipped, 710 shell tests passed. One welcome window before setup, then one browser window. Verified the theme editor, the selected pin after collapse and a password field with iCloud Passwords 3.4.1 installed but suspended. |
| Windows x64 | Cross-built on Linux, ran on Windows | 9/9 checks passed with the fixture. Opened and dismissed Command Bar, selected a pin, closed and reopened its folder and Space. The capture shows Blue alone in the collapsed pinned section. |
| Ubuntu 22.04 x86_64 in WSL | Native Linux, Xvfb and Openbox | 718 shell and 42 native tests passed. On first run only setup was visible. Edited colors and moved a stop, checked the live preview and the applied theme. Confirmed the default handler starts the shell and that the title stays OpenArc. The active pin survived collapsing a Space with two tabs in one folder. Compared pressed and resting labels on New Tab and a page. |

On composited X11, the toolbar and its open address field both started at x=719
on a 1600 × 1000 display at scale 1. The popup had started at x=721. Checked
the shortcut and toolbar versions of Command Bar and the shortcut tooltip.
Also checked the shape fallback without a compositor during development.
The interactive Linux profile completed email sign-in and sidebar sync. ChatGPT
authorization reached the account prompt. The separate test server intentionally
returned 503 to sync pulls after email verification.

No physical Linux desktop, Wayland, other scaling factor, Windows ARM64,
emulated run, live WebKit extension check or real password fill in this pass.

### 2026-12-20 · First Today drop and sidebar press animation

On 675e2140b, start with an empty Today and collapse a Space while its pinned
tab is selected. Drag that tab into the blank area below New Tab. The insertion
line belongs directly below New Tab, even if the pointer is much farther down.
Release and check that the tab is now in Today. Expand the Space and insert a
second pinned tab before the first. Press and release New Tab and a tab with
a favicon. Check for a common scale and a stable vertical baseline.

| Host | Mode | Result |
| --- | --- | --- |
| Ubuntu 22.04 x86_64 in WSL | Native Linux, Xvfb and Openbox, 1× | Both drops passed. The divider occupied one pixel. Frame captures showed less than 0.02 px of vertical movement at the center of the plus sign and favicon. All 719 shell tests passed. |
| macOS arm64 | Native, isolated Debug app | The first drop moved the selected tab from pinned to temporary while the Space stayed collapsed. Debug and signed Release built. All 711 shell tests passed. Xcode passed 747 and skipped 17 local sync integration cases and one SQLite performance probe that use separate runners. |
| Windows x64 | Cross-build only | The desktop app compiled on the Linux build host. No Windows UI run in this pass. |

The Linux captures cover X11 at 1× only. The second drop and press animation
were checked on Linux only.

## Desktop checks on 20–21 December 2026

For a repeatable engine switch, keep a pinned tab, a nested folder and temporary tabs in the fixture.
Compare tab IDs, URLs, placement, the selected Space and the visible engine at each step. A tab count
alone missed a duplicated launch address. On Windows the page shortcut fixture verifies the engine
before passing the first key. The first Ctrl+, belongs to the page and the second opens Settings.

| System | Observed result | Remaining coverage |
| --- | --- | --- |
| macOS 26.7.1, Apple Silicon | On 885446323 the 684-step background run completed. The menus disagreed with the reference and the agent returned one extra command. On d343198b0 the 19-step rerun with an isolated starting tab matched menu entries after a crash, docking tools and moving a tab. | Review screenshot differences and foreground input separately. A background launch cannot verify foreground focus. |
| macOS 13.7.4, Apple Silicon VM | On d343198b0 WebKit ran JavaScript on a local page. Chromium crashed six renderers in V8. After c1759ef80 the signed dcda164cb build rendered the same file and loopback page. Both Chromium and WebKit ran a callback, a dynamic import and WebAssembly. The guest recorded no new dumps. Requesting Ladybird below its minimum OS launched Chromium. | A universal framework alone does not establish Intel runtime support. |
| Windows 11 x64, 150%, isolated desktop | On aaa259b50 the Chromium, WebView2 and Ladybird keyboard sequences passed. The engine switch preserved nine tabs. The updater suite passed 11 tests. | Real installer upgrade, foreground composition, IME and additional scaling factors. |
| Windows 11 ARM64, QEMU with HVF | On aaa259b50 the clean guest reported a missing VCRUNTIME140.dll. With the ARM64 runtime, WebView2 rendered JavaScript and canvas on NTFS. On dcda164cb the caption fit at 800×600, but four of nine sidebar transitions left a button highlighted. On 6aba88546 all nine cleared and both pointer re-entry checks passed. With c6c0f4345 and 28c56ac96 the NTFS Chromium guest rendered two local pages, handled input and restored the session. | Native hardware and a clean installer run remain outstanding. |
| Ubuntu 22.04 x86_64, WSL2 | WebKitGTK and Ladybird switches each passed five checks on Xvfb and nested XWayland. On 52368cfb8 a second click on the checked engine reopened the restart dialog after Cancel. Retry restored both tabs with the unsaved tab selected. | Physical displays, native Wayland and GPU composition need their own runs. |

On f117e4c12 the signed arm64 build passed strict signature verification and 746 shell tests.
For the site controls replay, start with `blocked-page-open` and `blocked-page` before
`site-controls-page-open`. A fresh run starting on Green instead of Blocked produced a 52.7%
difference. All eight steps reported zero difference with the same initial page. The panel
opened, closed on Escape and opened again. Inspect the motion strips separately.

An extension's active-tab query can succeed while its panel remains visible. Verify both native
window IDs before Escape. After the key, require the owner to remain, the panel to disappear and
the shell to report that Escape closed it. On a background run, moving focus to a window can
dismiss the popup before the key is delivered. Keep older reports without a dismissal reason
under review even if the panel disappeared.

On d3f32e10a the signed arm64 build passed the Debug suite and 747 shell tests. A press outside
the extension's button no longer suppresses a quick click on the button. Both focused-page runs
opened the extension and returned the tab title. Targeting the panel in the background resulted
in `window_not_key`. Targeting its owner left the browser open and removed the panel, but the
shell recorded no Escape dismissal. In 731e818cd the driver posts Escape to the isolated
process without activating either window. Both runs on the f104d4666 binary and the e68a6af8d
replay verified the dismissal reason, the lost popup window ID and the surviving owner.
They do not identify the native first responder. A focused desktop replay and a second press
on the pinned button remain separate checks.

### Agent clicks, navigation and engine isolation

Start a fresh session with agent access off. Allow the test client, open its tab and select it.
On Windows and Linux include `agent-click-link` after `agent-heading`. Keep the step's
`agent-clicks.json` along with `results.json`. A double click must deliver both releases to a
button. A single or double click on a link to a new tab must create exactly one unselected
child of the same agent, even when the page calls `pushState` and the client omits the
change report. A link with `rel="opener"` must also retain its opener. Check the original
tab, fill and scroll, hand it off and revoke access. On Mac run `agent-sessions` with
`agent-changes` and `page-load-js-navigation` on all three engines.

On e68a6af8d Chromium created two children after a double click in both the isolated Windows
desktop and Linux Xvfb. A button-only double click missed that regression. On 760e60129
the regular link passed on both. An explicit opener still produced two tabs on Linux and
macOS. The engine must handle the first navigation to preserve the opener and referrer.
Only the repeated default navigation is suppressed.

For the engine check, inspect mapped files with `lsof -a -p PID -d txt` after opening a
document and after navigating. An open framework directory alone says nothing about loaded
code. A missing follow-up permission check leaves the notification result inconclusive,
even if the test used a fresh bundle ID. Keep that warning in the matrix.

On 2026-12-21, 245d5bca9 passed all 13 Chromium input steps on both Windows 11 x64
(isolated desktop, 150%) and Ubuntu 22.04 x64 (WSL, Xvfb). Each `agent-clicks.json`
recorded two button releases and one background tab owned by the session for each
link gesture. The explicit opener case reached “Opener kept”.

The signed arm64 build on macOS 26.7.1 passed 14 Chromium, 13 WebKit and 13 Ladybird
2026.51.1 smoke checks. Each engine had one inconclusive notification result because
the subset omitted the follow-up site permission check. The ordinary double click
opened one child on all three engines. Only Chromium ran the explicit opener case
on this Mac. The eight site controls comparisons reported 0.0% difference. Binary
hashes matched before and after each run. Both slices of the Ladybird framework
were packaged on Mac. This run covered only arm64 at runtime.

For a Windows pointer check, hide the sidebar and leave the pointer on its button for 0.25–0.7 s.
Move onto the native page, press Ctrl+S and check both the tooltip and the highlight. Repeat with a
quick move (under 0.1 s) and return to the same button. Verify that hover still works on re-entry.

For a profile check, assign every Space of Default to a second profile. In Profiles, select Default
under Settings for and choose Manage Search. On 5d767043d the Mac opened a Blank Window for Default
and kept the original saved tabs and Space assignment. Check the same action with a matching Space
to confirm it opens a tab in that Space.

On Linux use isolated X11 displays and temporary profiles for the two restart regressions.

- Run `script/gpui_shell/linux_engine_restart_check.sh /path/to/openarc NEW_REPORT_DIR` with the
  Chrome engine and shell library beside the executable. The script forces a failed save, cancels,
  selects the same engine again and retries after restoring writes. It checks all three binary hashes.
- Run `script/gpui_shell/linux_update_check.sh OLD.AppImage desktop-linux.json NEW_REPORT_DIR`
  with a disposable signing key and a newer signed AppImage beside its test feed. Cancel must leave
  the old version running. A separate acceptance run must restore the saved page in the new image.
  The test uses a loopback server and does not publish the feed. Verify that the confirmation appears,
  Cancel restores the page and ordinary Quit shows a second confirmation. Replaying both captured
  sequences on d6527172f passed. Replacing any one of those three states with its predecessor failed.
  A fourth argument (`full`, `webkit`, …) checks a change of edition: Settings already names it, and the
  same build's image of that edition must take the running one's place.

Keep the VM reports separate from native runs. Keep the original failures alongside reruns.
An ARM64 cross-build, a successful process start and a rendered page are three distinct observations.

### 2026-12-21 · desktop launch, permissions and renderer startup

| Environment and build | Action and evidence | Outcome |
| --- | --- | --- |
| Windows 11 ARM64, QEMU/HVF, NTFS, Chromium 160 | Launch 6aba88546 without the separate renderer, then with the renderer but the x64 snapshot. Reload the same HTML page after each failure. | Error 7 (12 code 71 launch failures) became error 3. The second case reached V8 read-only deserialization and crashed. Keep both diagnostic runs. |
| Same guest and shell, c6c0f4345 packaging and 28c56ac96 snapshot | Load a local page, exercise canvas, click a button, Tab to a link, press Enter, quit and restart. | JavaScript ran after both launches. Six renderers used the separate DLL. All 484 file hashes matched. Passing the address directly still returned 1 on this launcher. |
| Windows 11 x64, isolated desktop, Chromium 160 | Enable and disable SeparateRendererBinary on fresh profiles. Check four renderer processes in each run and the visible page. | Each used the expected module. Both rendered the script and canvas, quit with code 0 and retained all 474 file hashes. |
| Windows x64 Chromium and WebView2, Windows ARM64 guest Chromium, Linux x64 WSL2 Xvfb Chromium and WebKitGTK | Test the 83ded6112 launcher against the 97fa4068c shell. Pass a file URL or a local path containing a space first, then open another document on the same profile. | The first page opened and the running process received the second. Windows x64 also passed loopback HTTP with both small windows and ordinary tabs. In Linux the engine change after Cancel and retry restored both tabs exactly once. These launches exercised the executable directly. Installer registration still needs its own check. |
| macOS 26.7.1 arm64, signed Chromium, c6c0f4345 and 83ded6112 | On loopback request window management on the left, switch focus to the right pane and press Escape. Reload and request again, choose Block and reload once more. | The prompt stayed at the left pane. Escape left the decision at prompt. Block persisted. One GPUI window was present alongside a transparent engine host. |
| System web views, 383e02755 through d4f18c403 | Repeat a media request, change site settings before consent returns, replace the document, use a different profile and test private storage. | Core, shell and web view tests passed. WebKitGTK cannot identify the subframe origin here, so a saved Allow still requires confirmation. System consent on a device and migration of old WebView2 decisions remain unverified. |
| f941a5b8c, macOS Chromium, Windows x64 WebView2, Linux WSL2 Xvfb Chromium and WebKitGTK | Start without tabs. Open a foreground page, open a background page then select it, or enter a query before opening a page. | Foreground selection closed the untouched launch prompt. Background work kept it open and typed text survived. Windows x64 Chromium failed both preservation checks before d01f83fe0. |
| d01f83fe0, Windows 11 x64, Chromium on an isolated desktop | Repeat the four startup cases. Append text after the page loads. Try Escape and an outside click in separate runs. | All four passed. The field retained focus and both dismissal paths worked. All 474 hashes matched. Per-window captures do not establish how the desktop compositor handles transparency. |
| 8ac1448d4, Windows x64 Chromium and WebView2, Linux WSL2 Xvfb Chromium and WebKitGTK | Open README first, then ./tabs and license in the running instance. Launch without arguments in another profile. | Each engine showed one, two and three tabs in order. A bare tabs remained a command. An empty launch kept the initial command bar. All 478 Windows hashes matched. |
| afdc2e972 and 637ba0343, macOS 26.7.1 arm64, Chromium | On a background browser window open the popup twice without clicking the page again. Repeat after screen and tab sharing. | The action resolved the selected page. After sharing, the key event initially had no target. Even an addressed Escape reached a GPUI responder without dismissing the popup. With 637ba0343 all four explicit Escape events closed just the popup. Its document still measured 268×42 in a 260×25 viewport. |
| d24dcd1fb, Chromium, same Mac, Windows x64 at 150%, Linux x64 Xvfb | Wait for the initial 320×200 panel to fit its document. Compare the viewport with the content including margins on first open and reopen. | Both measurements agreed at 276×42 on Mac, 276×62 on Windows and 276×56 on Linux. The smoke harness now rejects the provisional size for this fixture. |
| 4b837eaa3, Chromium on Windows x64 and Linux x64 | Put focus inside the native extension page and press Escape. Repeat in a new popup. | Two addressed Windows Escape events closed the panel. A third, cancelled by the page, kept it open until an outside click. On Xvfb six Escapes and three outside clicks closed their own panels. Shift+Escape kept the panel open, the other window retained its state and Ctrl+T worked immediately after dismissal. |
| 4b837eaa3, signed macOS 26.7.1 arm64 | Repeat screen sharing and the popup action, compare eight site controls states and rerun WebKit. | Both Chromium checks passed. All eight comparisons reported 0.0% difference. WebKit had 21 passes, three warnings and seven skips. An earlier stale agent reference failure on d24dcd1fb did not recur in eight document probes or the full rerun. Its cause remains unknown. |
| 6ff05ee23, Linux x64 WSL2, bare Xvfb 1600×1000 at 1×, Chromium | Compare all four corners with the unobstructed background before auto-sizing at 320×200 and after fitting at 276×56. Reopen twice. | Before the fix each of 13 captures had eight black pixels per corner. In all 13 new captures every outside pixel matched the background. Two fresh profiles passed Escape from the native page and dismissal by outside click. Fractional scale and 2× have geometry tests only. |
| 60752dae8 harness with signed 4b837eaa3 macOS Chromium | Reopen after screen sharing. Read two matching page reports and capture the current window geometry. | The old harness accepted 320×42 and recorded a stale 320×200 frame. Both regression tests now pass. Both live windows measured 276×74 including the title bar, with a 276×42 viewport and document. |

Keep the two Windows Chromium focus controls separate. After entering a query and loading
a page, check the same field still accepts more text. Check both Escape and clicking the
page outside the field. An action that only evaluates JavaScript can pass behind a stale
command bar. Verify the page is visible in addition to checking the navigation history.

## Window requests and restored input · 21 December 2026

Test the OS launcher as well as shortcuts inside a running window. Start each series
with separate data, then use the same data across a clean quit and relaunch. Record
the active field, selected URL, HTTP request and window count. On X11 compare the
stacking order with the focused XID and record which local test page receives a key.
A successful GET can precede a tab disappearing when the previous window loses focus.

| Build and environment | Action and expected result | Observed |
| --- | --- | --- |
| 324521044, Linux x64, GIO in WSL2 | Start the browser, a desktop action and a site app from paths containing field codes, shell punctuation and an equals sign. Replace a moved launcher and a conflicting desktop-specific HTTPS handler. | All 39 path probes passed. The active executable changed, and the image and mail handlers stayed intact. |
| 5f79ef606, Xvfb with and without KWin, Chromium and WebKitGTK | Right-click a link in a regular or private window. Open it in another window, quit and restart. | Regular windows kept both tabs with independent selections. Private links stayed in private windows and did not restore. |
| 9a37e9275, Linux x64, Xvfb with and without KWin | Request New Tab after restoring one or two pages. Type, dismiss, press a key, reopen and submit. Repeat after a private launch and a background CLI open. | All 16 Chromium restore checks passed. The visible page received the key in both configurations. A separate 44 launch checks passed on Chromium and WebKitGTK. |
| 197f6aad7 checks on 9a37e9275, Linux Chromium, KWin | On the Peek fixture run page-menu-link-reopen, page-menu-link-window and page-menu-link-source together. Use the context menu and Return. Close the new window. | Peek stayed selected and the Green tab count rose by exactly one, including with another Green already present. |
| 5e313a730, Windows 11 x64, 150%, isolated desktop | Launch and forward --new-window, --new-tab and --incognito with a URL, leaving the small window preference on. | All 12 combinations passed on Chromium and WebView2. Chromium continued to route ordinary links to small windows. |
| 963d0419c, same Windows host | Send an ordinary URL twice to WebView2 and repeat with --new-tab and a URL. | One regular window showed the requested tabs without an empty field over the page. |
| 1eb286e3e, Windows 11 ARM64 guest, QEMU/HVF | Run the unsigned NSIS installer and update it with the same package. Open HTML through the registered handler and uninstall. | All 486 files matched after each install. The registered path containing spaces loaded in Chromium. Removal kept the fixture profile. Signed version migration and physical ARM64 remain unverified. |
| 9a37e9275, signed macOS 26.7.1 arm64 | Run the isolated smoke fixtures in Chromium, WebKit and Ladybird. | Respectively 28, 21 and 23 passed. No failures. Eight warnings cover notifications, passkeys and typing in plugin settings. Thirteen cases skipped across WebKit and Ladybird. |

Keep the initial private window separate from the first regular window. When a desktop
task creates a regular window, verify both the owner behind the field and the page
receiving the next key after Escape. A popup can appear above a different window.
Expect an external URL to replace an untouched startup prompt. A background agent
opening a page must leave an in-progress query editable.

## Upgrading a profile and opening links on Linux · 21 December 2026

Use an isolated bundle identifier and keep it and the runtime suffix across versions.
Quit the old browser with the selected page visible. Compare the saved tab IDs from
SQLite, since a running AppKit window exposes a different set of IDs to the CLI.
Check the selected document itself, then repeat after quitting the new version.

| Environment | Scenario | Observation |
| --- | --- | --- |
| macOS 26.7.1 arm64, 0.5.14 (36) to 9a37e9275 (37) | Open a profile from the Full or WebKit edition in the corresponding engine in the new Full app. | Both retained six tab records in order, two pinned tabs, an empty Reading folder, both Spaces and the Work theme. Orange stayed selected and readable on both launches. Work opened Gray. The source packages passed Developer ID verification. The test copies were re-signed. This exercises profile reuse, not Sparkle installation. |
| Windows 11 ARM64, QEMU/HVF, published preview 35 to 37 | Run NSIS with /S, create a test profile, quit, run /S /UPDATE and launch without a URL. | With the VC runtime on the process path, 483 installed files matched each payload. All 441 regular profile files retained their hashes. The restored page read its old localStorage value. WebView2 was requested and chrome.exe owned the window. The active page engine was not recorded. |
| Same guest without the VC runtime | Start 35 and run 37 with --version. | Both failed with 0xC0000135. These packages predate the app-local runtime in adf24d5b7. The earlier clean installation of 1eb286e3e above tested that fix. A cross-version installation ending on that branch build remains untested. |
| Ubuntu 22.04 x64 in WSL2, 70708a2a1 to b1645190a | In Xvfb load Xcursor.size and Xft.dpi with xrdb before starting WebKitGTK. Move the pointer over a link. | The old process crashed in Xcursor during the first resource lookup. The same link worked on an empty X server. The new build initializes Xlib before GTK. Hover changed the page title and the unsaved-session test restored both tabs in Chromium. |
| b1645190a, headless Weston with XWayland, with and without KWin | On Chromium and WebKitGTK at 1× and 2× use Ctrl+T, type a URL, press Escape, repeat with Return and open a link in a second window from the page menu. | All eight runs kept Red in the original window and loaded Blue in the new one. At 2× both engines reported 602×418 CSS pixels under KWin and 602×440 without a window manager. Chromium reported devicePixelRatio 2 and WebKitGTK reported 1. |
| b1645190a, Weston without DISPLAY | Request each graphical engine and verify exit 1. Run the standalone headless service separately. | A new GUI exits with code 1 and reports the XWayland requirement. Before 70708a2a1 the WebKitGTK process stayed alive without a window. A separate check found Preferences unchanged and no agent.sock after a GUI launch without a display. The headless suite completed 14 checks, including starting its own Xvfb. Account tests were skipped. Native Wayland rendering remains open. |

Keep the first cursor change in `script/gpui_shell/linux_engine_restart_check.sh`.
An empty X resource database can hide the failure. On macOS, run the plugins smoke
check with the Settings step enabled. After 6087454ba the check scrolls the field into
view, clicks it and sends keys to the isolated app. Require the plugin to return the
edited greeting. An accessibility row alone cannot prove the field accepts input.

### Link menu position at 2×

Check the location independently of the selected command. Use a full-page link on a
1680×1000 screen with Xft.dpi set to 192. With the page at (456, 144), right-click
at (1008, 397). A 448×560 menu fits below the pointer and to its right. Compare
the popup's screen origin with the pointer, allowing one device pixel for rounding.
Then choose Open Link in New Window and check both documents.

On b1645190a, Chromium opened at (1008, 398). WebKitGTK opened at (1112, 90)
under both KWin on XWayland and KWin on Xvfb. The same error occurred without a
window manager on XWayland. At 1× both engines opened at the pointer. The link
opened in the correct window in all these cases.

In b40903fff the GTK bridge converts widget coordinates to device pixels and the
shell converts those pixels to points using the owning window's scale. The Rust
test covers 1×, 1.5× and 2×. After the WSL restart, all nine WebKitGTK
runs on da65fae34 put the menu at the pointer. A separate test with
`GDK_SCALE=2` exposed clipping of the right and bottom edges. See the
scaled page checks below.

The engine restart test on b1645190a logged BadWindow. Its final assertion
could pass on a failed X11 query. After a4ba3909d require the restored PID
to exit and a successful query of the root window's children. Shell tests simulated
a live process, a lingering window and a failed query. Each failed the check.
The original X11 error remains unattributed.

### Signed local macOS builds · 21 December 2026

On macOS 26.7.1 arm64 the complete smoke suite on b1645190a recorded 29 passes
on Chromium, 22 on WebKit and 24 on Ladybird. There were five warnings. All
three engines lacked a conclusive notification permission control. The two passkey
checks ran in re-signed copies without the required keychain group. Seven WebKit
checks and six Ladybird checks were skipped. No assertion failed.

On b40903fff the signed Full app passed six focused checks per engine, covering
architecture, engine loading, sandboxing, navigation, plugin settings and stability.
The eight visual comparisons for the blocked page and site controls reported zero
difference. The capture included 47 opening frames and 44 closing frames. Keep
visual results in review. The executable, shell and Chromium framework hashes
were unchanged across each run.

### Windows update arguments · 21 December 2026

In a clean Windows 11 ARM64 guest (26300.9457, QEMU/HVF, ACP 1252), install
0.5.14 (35). Write a quoted log path containing spaces, Cyrillic and Japanese
to the updater's UTF-8 file. Run setup with `/S /UPDATE /RELAUNCH`. Check the
new process's command line and require a nonempty log at that exact path.

The archived 0.5.15 (37) installer returned success but corrupted the path.
The restored Chromium tab also crashed with code 7. Its archived layout fails
the current preflight because it lacks `chrome_renderer.dll`.

For the installer retest, package the 37 application files with NSIS from
96766e9fe and the ARM64 VC runtime. Use WebView2 in both versions. Verify
the engine of the restored tab and its saved local storage. Start a redundant
`--after-update` process and count the windows again. Repeat setup with the
executable held open, start the browser manually while setup waits, then
release the file. Verify the queued UTF-16 arguments take precedence and
the browser opens once without `--after-update`.

All 12 checks passed in that guest. Both installer hashes matched before and
after. On native Windows x64 (ACP 1251) all 14 argument tests passed, including
1023 and 1024 UTF-16 units for the complete command. Run the focused
`test_relaunch_keeps_utf8_switches_or_omits_the_whole_invalid_line` test in
`script/test_windows_release_tools.py` with NSIS installed to repeat them.
The packages were unsigned. A current signed Chromium upgrade on hardware
still needs a separate run.

### History and private browsing · 21 December 2026

On macOS 26.7.1 arm64, start a fresh window and visit Blue and Green in the
same tab. Open History while the empty launch prompt is still present, then
again with the page focused. Build b40903fff left the prompt on top. WebKit
and Ladybird displayed an unavailable page. Ladybird also recorded Green as
the title for Blue.

On caadaa2cc, the signed Full build passed seven focused smoke checks per
engine, including navigation and the two address/title pairs. The isolated
copies kept Chromium's own History. WebKit and Ladybird displayed both
entries in GPUI. Neither loaded Chromium during the smoke navigation.

| Action | WebKit and Ladybird on macOS |
| --- | --- |
| Type a missing term, Escape, then Blue and Return | Empty list, both rows restored, Blue opens |
| Back, Forward, Back, Down twice, Return | Same tab throughout. Green opens from the second row |
| Enter the internal address and click Green | Green opens in that tab |
| Send Command-Y directly to a focused page | History opens. Typing a query and Return together also works |
| Visit Violet in a private window and open History there | No rows. After closing that window only Blue and Green appear in the ordinary list and CLI |
| Use Russian and Light, navigate through the CLI, go back, search again | Localized search accepts input after traversal |

These engines use the existing profile store. Their own visits last for the
session. Two separate stores passed the Rust isolation test. In WebKit, create
a second ordinary profile from Settings and open Violet. Its history showed
only Violet. The default profile still showed Blue and Green. Ladybird supports
one persistent profile per process, so the two-profile test covers WebKit only.
The new
`history_view_steps` checks on Windows and Linux require a current build
and the fixture server on WSL. SSH connections reset after an I/O failure,
so this run gives no result on either platform.

In the eight Chromium visual comparisons the largest reported difference
was 0.02%. In three captures it was confined to the Blue tab's fallback
favicon. Blue has no icon and the same fixture host serves two different
icons. The reference was unchanged. The motion recordings contain 41 opening
and 48 closing frames.

### History deletion and suggestion removal · 21 December 2026

On macOS 26.7.1 arm64, visit three local pages in the same tab. Open
History with Command-Y and select the middle page, Green. Cancel deletion
once, then confirm it. Search for the exact filename twice, closing the
command bar between searches. Look up the first page, Red, which is no
longer open. Revisit Green, navigate away and repeat its search.

| Build | Result |
| --- | --- |
| eea6cb41c, Chromium | After confirmation the engine had removed Green. Both command bar queries and both CLI reads still returned its URL. |
| aa296310c, generated bindings in 7ae0be375, Chromium | Cancel preserved all three URLs in SQLite. Confirmation removed only Green from the database, CLI and history suggestions. Red stayed searchable. Revisiting Green restored one visit and the history row. |
| Same signed bundle, WebKit and Ladybird | A private window did not list ordinary visits. Opening Violet there did not add it to the regular window. Both ordinary visits remained. |

The shell retires pending Chromium rows when the profile database changes.
An unrelated write can temporarily hide a pending visit until Chromium
commits it. The core checks rollback journals, WAL and an exclusively locked
database. The later Chromium History checks below include confirmation,
cancellation and a new visit after reopening the browser on all three systems.

Two of the previously skipped Peek motion tests failed when their original
recordings were supplied. The input and motion dictionaries still used the
old name for the reference window. With f173b1f2a all 124 GPUI harness tests
passed using the original frames and measurements. This verifies offline
analysis. Current-build frame timing needs a live recording.

### Counting visits and finding renamed pages · 21 December 2026

Use a separate profile per engine. Visit Green, then Blue. Type the Green
filename in the command bar, press Down and Shift-Delete and reopen the bar.
The suggestion should disappear while the History page still lists Green.
Revisit Green. In a new History tab, choose its row, go Back, then Forward.
Record the active engine, title, URL and visit count at each step. A change
of title on its own must leave both the count and visit time intact.

| Target and build | Observation |
| --- | --- |
| macOS 26.7.1 arm64, WebKit and Ladybird, 132e47c10 → e761dab13 | Both engines now record one visit on leaving History and one on Forward. Changing the title after Forward preserves the third visit. |
| Windows 11 26300 x64, Chromium, e761dab13 | The CLI now gets two visits on the first revisit and after SQLite catches up, with an explicit agent socket and with the runtime suffix alone. |
| Windows x64, Ladybird, e761dab13 → 99c16ba37 | Back used to work only if History opened in the existing tab. With the resolved document in the new tab, Ctrl+H, row selection, Back and Forward show History, Green, History and Green. |
| macOS arm64, Chromium, e761dab13 → 99c16ba37 | A provisional blank between identical address events doubled the initial count. Six distinct fixture URLs each returned one visit before and after a rename with limits 1 and 100. Reopening the first returned two, including after SQLite wrote its row. |
| macOS arm64, WebKit and Ladybird, b418a8dfe | Start with seven dated visits in a test History database. The first visit now gives eight and the next gives nine. A search for the old title returns no rows. The existing fixture with 22 undated visits continues to count only the two local visits. |
| Windows x64, WebView2 and Ladybird, b82e74199 | The seed query confirmed seven visits. Two visits and Forward raised this to ten. Giving the saved row one more visit and a later title made the new title searchable with eleven visits. Removing the saved row restored the local title and three visits. |

The database changes are fixture writes. The engines used separate runs.
These checks do not establish simultaneous operation of two live engines
or clear-all behavior. The Windows tests used a private desktop, posted
keys at 150% and PrintWindow. A black margin around a separately captured
popup needs inspection on a composited desktop. WSL reset the SSH connection
before login on this run. See the subsequent Linux checks below.

### Imported search results with a locked History database · 21 December 2026

Seed a fresh profile with a dated row for one URL and an import-only row
for another. Give each seven visits. Confirm both are searchable. Hold
`BEGIN EXCLUSIVE` on the test database, navigate to the import-only URL
and read its visit count. Release the lock and read again. Both reads should
give one local visit. A title change should leave the count unchanged.

| Environment | Observed result |
| --- | --- |
| macOS 26.7.1 arm64, WebKit, b82e74199 | Eight visits at both reads. The Rust reproduction also returned eight. |
| macOS 26.7.1 arm64, WebKit and Ladybird, 86106347f | One visit throughout. The separate dated row still reached eight and then nine visits. A newer saved title replaced the local match, and deleting the saved row restored the local match. |
| Windows 11 26300 x64, native debug, WebView2 and Ladybird, 86106347f | Both returned one during the lock and one after release. The first WebView2 attempt omitted the initial import query and the post-release read. A fresh profile passed both on replay. |
| Chromium on macOS arm64 and Windows x64, 86106347f | Separate fresh-profile controls returned two on revisit. These runs did not hold an external write lock. |

The macOS tests used isolated copies of a signed Full build. The Windows
tests used a private desktop. The original binaries matched their SHA-256
records after the runs. This covers a synthetic lock in one profile.
Concurrent live engines, Windows ARM64, Intel Macs and earlier macOS
versions still need separate checks.

On macOS 26.7.1 arm64 all three engines passed the eight selected smoke
checks each, including navigation, title changes, isolation and stability.
The initial window matched the saved image. The eight suggestion steps
had no reference. Inspect selection and removal visually when replaying
them. No reference was replaced.

### Scaled pages and input · 21 December 2026

Run `script/gpui_shell/linux_check.py --engine=webkit --gtk-scale=2 window webview-active webview-page webview-geometry find-matches find-matches-closed`
and repeat at the default scale. Only compare visible GTK pages. Unmapped
tabs can retain a large window inside a 1×1 placeholder. That caused a
false failure in the first geometry check.

| System and build | Reproduction | Observation |
| --- | --- | --- |
| Ubuntu 22.04 x86_64, WSL2, da65fae34, KWin over Xvfb and headless Weston with XWayland | Set Xft.dpi to 192, GDK_SCALE to 2 and GDK_DPI_SCALE to 0.5. Open a page with a border and click near the lower right. | GTK created a 2408×1672 page inside a 1204×836 holder. Two borders and the corner event were missing. |
| Same environments, 85d3dd142 | Repeat on WebKitGTK, then use the link menu to open a second window. | The page reported 602×418 CSS pixels at 2×. All borders and the corner event returned. Menu and pointer were both at (1008, 397). Red stayed in the original window and Blue opened in the new one. Both six-step driver runs passed. Chromium opened its menu one device pixel below the click. |
| Xvfb, Chromium, 85d3dd142 | Open, type into and dismiss the command bar. Compose Korean with DevTools and enter nihao through IBus Pinyin. Press Space. | All nine steps passed. The first run checked the caret against approximate window bounds. The committed text was 한你好. |
| Xvfb, Chromium, 215f02115 with driver 9cf4846f1 | Repeat with the textarea bounds calculated from the page frame, display scale and window origin. | All nine steps passed. During composition IBus reported (529, 121) inside the field (462.2–1023.2, 112.2–364.2). Input committed as 한你好. |

The driver rejects relative coordinates and records the last absolute
position during composition. This checks that the reported position is
inside the field. Exact placement after each keystroke, a physical IME
and native Wayland remain untested here.

In two trials on unmanaged Xvfb, sending Ctrl+Q immediately on focus
left the restored process running. Neither trial recorded a quit dialog. On 215f02115
the test clicks the restored fixture, waits for focus below the window's
direct children, checks the prompt's PID and clicks Quit inside it.
Three consecutive runs restored both tabs exactly once and confirmed
that the PID and window disappeared. One still logged an X11 BadWindow.
Four more runs with per-command diagnostics did not reproduce that message.
The exit code of the relaunched process is unknown. The test checks its absence.

### Profiles and History after reopening · 21 December 2026

* 672a2daaf keeps the saved profile order and consistently sorts additional
  folders discovered on disk. Before the fix, APFS and Linux tmpfs produced
  different orders. All 613 regular core tests and two separate 50,000-URL
  measurements passed on each. Windows 11 x64 ran all six profile tests
  across two filesystems. Two SQLite tests failed with SQLITE_BUSY on the
  WSL share and passed on local NTFS.
* On Chromium, visit Green and Blue, select Green in History, cancel once
  and confirm on the second attempt. Quit, inspect SQLite, reopen and
  search for both entries. Visit Green again and quit. On Windows 11 x64
  at 150% (da65fae34 and 85d3dd142), KWin on Xvfb (85d3dd142) and macOS 26.7.1
  arm64 (85d3dd142), Green was absent after the first exit and had one
  visit after the second. Blue remained. Windows used a private desktop
  with posted input. Linux used xdotool. Both recorded exit code zero
  twice. On macOS the background test waited for both PIDs to disappear.
* On WebKitGTK at 85d3dd142, query the import-only title explicitly before
  taking the exclusive lock. The unfiltered list omits it. One visit
  was counted during and after the lock. The dated control reached eight
  and then nine visits. The original SQLite row still held seven after exit.
  The process mapped WebKitGTK and did not load the Chromium shell.

### Signed Full build 85d3dd142 · macOS 26.7.1 arm64

The original bundle passed strict signature verification. The smoke
copies were re-signed under separate bundle IDs. SHA-256 checks covered
the launcher, shell and both bundled engines before and after each run.

| Engine | Pass | Warn | Skip | Fail |
| --- | ---: | ---: | ---: | ---: |
| Chromium | 30 | 2 | 0 | 0 |
| WebKit | 23 | 2 | 7 | 0 |
| Ladybird | 25 | 1 | 6 | 0 |

No launch prompt was seen. Each run lacked a later system prompt that
would establish a first decision. Chromium delivered the test notification
after site consent. Passkeys on Chromium and WebKit still require a copy
with the keychain group. The skipped cases cover extension access and
popups, the built-in blocker fixture, Cast, screen sharing and translation,
plus site notification consent on WebKit.

In two separate upgrades from 0.5.14 (36), start on the matching Full
or WebKit edition. Create two Spaces, six tabs including two pins, and
an empty Reading folder. Select Orange. Quit, replace the isolated app
with the new Full build and open the same profile twice. The Chromium
and WebKit runs each passed 21 checks. Tab IDs and order, placement,
folder records, Space identities and colors survived both launches.
Orange stayed readable and Work showed Gray. This tests profile migration.
The updater and the user's installation were outside these two runs.

### Page corners below Developer Mode · 22b213626

Serve the same solid-color page on 127.0.0.1 (Developer Mode) and
127.0.0.2 (ordinary). In one tab, navigate to the first host, then the
second, then back to the first. Expect square upper page corners exactly
where the developer bar meets the page. All four corners round without
the bar. The two lower corners stay rounded throughout. Repeat with
docked tools, which own the frame corners along their edge.

* Ubuntu 22.04 x86_64 on WSL2. On 20baffcac at 2×, 32 pixels of the
  window background showed through each upper 12×12 corner in Chromium
  on Xvfb and WebKitGTK on Weston/XWayland. The same checks on 22b213626
  found zero with the bar and 32 without. Lower corners retained 32.
  The three navigations passed on Chromium at 1.5× on Xvfb and at 2× on
  XWayland, and WebKitGTK at 2× on XWayland. WebKitGTK at 1× also passed
  the attached case. These were KWin sessions on virtual displays.
* Windows 11 26300 x64, Chromium, private desktop, 150%. The visible
  page holder's Win32 region included both upper corner points with the
  bar, excluded both without it and included both on return. Neither
  lower point was included. The process exited with code zero. This
  checks geometry and PrintWindow output. It does not test a physical
  desktop compositor.
* Rust tests cover attached and standalone page geometry and split
  panes beside docked tools. The docked cases were geometry tests only.
* macOS 26.7.1 arm64, Chromium, isolated copy on a virtual display.
  Navigate with Command-L between 127.0.0.1 and a test subdomain of
  localhost serving the same blue page. The upper edge moved by 40 pt
  as the developer bar disappeared and returned. Both upper corners
  filled with blue under the bar and rounded without it. Lower corners
  stayed rounded. The tab ID did not change.
  Control-D also toggled the bar off and back on after a click in the
  page and after a click in the sidebar. The initial background keystrokes
  without a focus click left the menu and capture unchanged. Check the
  menu label and frame after every transition.

### Restored profiles, approvals and site data · 8f1f06ea5

* Use two restored tabs on the same loopback origin. Enable ad blocking
  in Default and disable it in Work. Serve one test script and one element
  targeted by a hiding rule. Check both the HTTP requests and computed
  style at startup, after switching to each tab and after reload.
  On Linux, the 237c798d7 shell with the new engine still blocked the script
  and hid the element in Work. Passing the profile through the filter alone
  left Chromium's first load wrong until it read the saved settings at startup.
* On macOS 26.7.1 arm64 (isolated Full copy on a virtual display), Windows 11
  build 26300 x64 (private desktop) and Ubuntu 22.04 x64 (WSL2, Xvfb with
  KWin), Chromium and the respective system view all blocked and hid in
  Default and allowed and showed in Work. On Linux a subsequent incognito
  window on the same host still blocked and hid. Before and after each run,
  hashes matched for the shell and bundled engine binaries under test.
  The checks did not hash system WebKit, WebKitGTK or WebView2 binaries.
  Windows ARM64 has a cross-built PE only for this revision.
* Ladybird uses one persistent store, Default. On Linux Xvfb, run
  `script/gpui_shell/linux_ladybird_clear_check.sh` against the packaged
  host. Return on the confirmation kept both a cookie and a localStorage
  value. Clicking Delete reopened the same tab with neither value, removed
  the test cache entry and preserved three adjacent files. Bare Xvfb
  needed explicit focus on Settings for the second click after Cancel.
  The replay with that driver change (194e9f444) passed. On macOS a click
  opened the Ladybird confirmation and Escape returned to Profiles with
  no restart marker. Native Windows tests checked the running-host lock
  and revocation after a failed restart. Full UI restart after deletion
  was exercised only on Linux.
* The desktop sign-in path requires a separate approval for the exact
  origin and account in Default on Chromium or Ladybird. The checks
  cover cancellation, profile selection and the first password field.
  A request to fill a form does not establish that a site accepted it.
  No real account was exercised.
* The Windows x64 QuickJS self-test and local-resource checks ran inside
  LPAC. The network check failed at WSAStartup with 10107 before the
  connection attempt. That build still disabled plugins and REPL. The
  December 21 check below covers the replacement launcher.

### December 21, 2026 · Windows plugins and desktop REPL

* Windows 11 x64 (build 26300), private desktop, Chromium, isolated data.
  The [LPAC check](windows-plugin-sandbox.md) verifies the parent control,
  child token and observed denials. The initial failure at Winsock startup
  alone never counts as a pass. Both the REPL and an approved plugin ran
  via the packaged helper. The REPL retained variables across calls and
  reset them without closing its page. A missing helper blocked both.
* On b5d109dd2, restoring the helper and listing plugins restarted a
  failed activation. On a43e2bf86 the same two list calls left it off.
  A subsequent explicit activation read the prior counter. 9ec46f2e5
  also cleared the old missing-helper error. Normal exit with two active
  hosts left zero staging directories. Windows ARM64 has a cross-build
  of the launcher, DLL and helper, without this native runtime check.
* On 7d5cd704f the Windows and Linux Chromium copies ran a fixture plugin
  against a local HTTP server. A response too large after JSON encoding
  was rejected. The next request followed a permitted redirect and returned
  the expected status, header and body. A redirect to an unlisted host
  failed before the server received it. Tests covered HEAD and the raw
  response limit. Linux ran in Ubuntu 22.04.5 under WSL2 with Xvfb and
  KWin. This exercises X11 and the system keyring in an isolated D-Bus
  session, not a physical GPU.
* On Linux the seccomp test sometimes confined its worker before thread
  initialization. The original test process failed 191 of 200 starts.
  After aca74149b all 200 attempts returned the expected code. The test
  now waits for the worker just as the production host already did.
* On macOS 26.7.1 arm64, the signed local release at 7d5cd704f passed
  750 tests with 18 skipped and no failures. The isolated Chromium copy
  exercised the REPL, the HTTP policy and the plugin secret API. The
  background driver did not enter text into the inactive settings window.
  In a focused Sequoia guest the same build accepted keyboard input,
  returned the saved value to the plugin, masked it on reopening and
  cleared it after Command+A and Backspace.
* Tart guests on Apple Silicon ran Sonoma 14.8.7 (583f3a4ad) and
  Sequoia 15.7.7 (b5d109dd2 and 7d5cd704f). Chromium, WebKit and Ladybird
  ran local pages with JavaScript, Wasm and trusted pointer and keyboard
  input. Each restored the URL and local storage after exit. Neither
  alternate engine loaded Chromium. Signatures and four binary hashes
  matched before and after each run. No crash reports appeared.
* Two Ladybird captures need follow-up. On Sonoma a restored page had
  reported ready but stayed white until the window gained focus. Two more
  restores painted without activation. On Sequoia at 7d5cd704f an early
  file URL capture was white. Selecting that tab and a fresh launch both
  showed the page. All three background restores painted. These runs did
  not establish a cause or a bound on time to first paint.
* The Intel release cross-build at 7d5cd704f contained an x86_64 slice in
  all 118 Mach-O files. Intel acceptance here covers compilation only.

### December 21, 2026 · WSL2 graphics and Intel runtime · 1f75e22e9

On Ubuntu 22.04.5 x86_64 under WSL2, run an isolated KWin session
with a local WebGL 2 page. Draw 60 animation frames, then read one
pixel and inspect the window capture. Open the command bar with Ctrl+T
and dismiss it with Escape. Verify the URL, process exit status and
hashes of the launcher, shell and Chromium before and after each run.

* With `MESA_D3D12_DEFAULT_ADAPTER_NAME=NVIDIA` set only on the test
  process tree, GPUI selected the GL adapter backed by D3D12 on the
  GeForce RTX 5090 Laptop GPU. Chromium's ANGLE reported the same GPU.
  At 1× and 2× on Xvfb and 2× on Weston with XWayland, the pixel was
  RGBA (64, 191, 255, 255) in WebGL and the matching color appeared in
  the captured window. Keyboard, exit and hash checks passed.
* With automatic adapter selection, these Xvfb sessions used llvmpipe
  at both scales. The software-only control at 1× agreed. Chromium
  reported WebGL 2 blocklisted in all three. GPUI still drew the UI.
  The NVIDIA result tests GPU rendering through Windows. It does not
  test a native Linux graphics driver or physical display output.
* With only Weston's Wayland socket, the control client submitted frames.
  The same OpenArc executable exited with status 1 requesting X11. That
  revision required XWayland. See [Native Wayland](#native-wayland) for the new path.

The Mac x86_64 build contained all 118 required Mach-O slices. Test
copies ran under Rosetta on Apple silicon with Chromium, WebKit and
Ladybird. The cold launch in one repeat took 49 seconds. Chromium
reported Rosetta as unsupported. A delayed popup reproduced a read of
the initial blank document. The check now waits for the heading and
verifies the tab ID. A later POST popup timeout and a translation timeout
did not recur together on the last repeat. Keep the earlier failures.

Opening a page after a plugin grouped, moved and closed two tabs crashed
Ladybird on both architectures. After 017545473 the plugin check saw
the next document on arm64 and translated x86_64. The full translated
Ladybird run had 25 passes, one warning and six skips. The harness uses
the crash capture time to distinguish late reports from a new crash.

### December 21, 2026 · Press animations · 0461fabe6

Press a tab and New Tab, hold through the spring, then release. Check
the position of the icon, title, background and any trailing controls
together. The row keeps its layout and hit targets. Check a long title
with a mute button for a changed truncation point.

* On macOS arm64 at 2×, the favicon center stayed at y = 36 across 60
  captured frames. The plus sign varied by less than 0.1 device pixel in
  63 frames. The long title kept the same ellipsis. The background test
  copy reported activation and immediate deactivation during posted input.
  Keep the visual results under review for focus behavior.
* On Linux x86_64, recorded 130 frames per control at each of 1× and 2×
  on Xvfb with KWin and Chromium on the NVIDIA adapter through WSL2.
  The dashed localhost border followed the tab. Ctrl+T and Escape
  returned to the same page. The shell suite passed 801 tests.
* On Windows 11 x64, a WebView2 copy ran on a separate desktop at 150%.
  Sending window coordinates as client coordinates missed both rows.
  After conversion, the row and plus compressed, a short click opened
  the command bar and a long press opened Recently Closed. Escape
  returned to the same page. Windows ARM64 was cross-built only.

The signed arm64 build passed 750 tests with 18 skips. Isolated copies
passed the selected smoke checks for Chromium (6), WebKit (4) and
Ladybird (5). WebKit and Ladybird loaded without Chromium. After local
installation, the signature and all six executable and framework hashes
matched the build. No release was published.

## Native Wayland

Tested the code at `10e75efae` on Ubuntu 22.04 x86_64 under WSL2. The
previous shell exited with status 1 when only the Wayland socket was
available. On each run, Sway used a headless output, disabled XWayland
and reported an OpenArc xdg-shell window with no DISPLAY in the session.
Each engine started with a fresh profile. The output measured 1366 × 800
at 1× and 2732 × 1600 at 2×. The shell, Chromium library and Chrome binary
matched their SHA-256 checks before and after each run.

| Engine | 1× | 2× | Build or additional check |
| --- | --- | --- | --- |
| Chromium | Pass | Pass | Linux embed API 19, Chrome SHA-256 prefix `be74bd9a6f42`. |
| WebKitGTK | Pass | Pass | The standalone GTK frame and input test also passed at both scales. |
| Ladybird | Pass | Pass | Linux host with libraries from `d43b0f6`. The host test confirmed that ordinary and plain-text paste both fetched fresh clipboard text. |

In each run we used a virtual pointer and keyboard through Sway and
inspected compositor captures. Click the test button, type in the page,
copy into the command bar and paste different text back into the page.
Open the page menu, the tab submenu and the reload tooltip. Scroll and
press Home. Hide the sidebar and check that the page grows. Open the
command bar, cancel it, then open a blank tab and close it. All six runs
returned to the page with the edited text intact. For the setup see
[Building and checking on Linux](gpui-shell.md#building-and-checking-on-linux).

X11 controls on Xvfb with KWin loaded the page and opened and dismissed
the command bar on Chromium and WebKitGTK. The Linux Rust suites passed
805 shell, 12 Chrome and 24 webview tests. The runner passed 26 tests.
The macOS shell passed 789 tests. The Mac debug build, test action and
signed local release passed.

GPUI selected llvmpipe in a separate Wayland renderer check. Page frames
cross the engine boundary in CPU memory. These runs do not establish
physical GPU performance or WebGL support. The full pinned Ladybird
build, mixed fractional scales, IME preedit, external file drops and
rich clipboard formats still need separate checks.

## Desktop performance checks, 2026-12-22

The last application revision tested was `45278e5e0`. The HTTP fixture
and test executable lookup changed in `5d53977e0`. These results cover
isolated copies and synthetic profiles. They do not establish release
readiness across all architectures.

### macOS 26.7.1, Apple Silicon

The signed arm64 build passed 15 selected Chromium smoke checks, nine
WebKit checks and nine Ladybird checks. The latter two ran without
loading Chromium. The GPUI shell passed 807 tests. The main test action
passed 750 and skipped 18 opt-in tests. Separate runs of those suites
completed all 19 Swift HTTP scenarios and all 26 applicable SQLite cases.
The database ran on loopback in a disposable container with tmpfs storage.

* With 500 tabs and 5,000 bookmarks, the first results after typing in
  the command bar took 98.4/115.1 ms before and 62.9/71.0 ms after
  (median/p95, 62 warm samples each). Events targeted the background
  copy. ScreenCaptureKit sampled the result at 60 Hz. Opening with
  Command-T alone did not show a consistent change.
* With 400 pinned tabs sharing two images, median main process footprint
  after restoring the session fell from 416 to 300 MiB over five launches
  per build. Automatic video PiP retained the site label and dropped the
  playback overlay. Its main process footprint fell from 483 to 300 MiB
  over three 60-second intervals. CPU ranges overlapped.
* With another writer holding the database, clearing Today left all nine
  tabs intact. Once the writer released the lock, clear, undo and restart
  preserved the active tab. The test pressed Undo via Accessibility.
* Opening and closing groups of 49 pages still increased process
  footprint after 60 seconds of rest. The test extension was present.
  These observations cannot distinguish retained allocations from
  allocator behavior.

### Linux x86_64, Ubuntu 22.04 under WSL2

The Rust suites passed 831 shell tests, 52 native tests, 13 Chromium
tests and 24 webview tests. The shell HTTP suite completed 19 scenarios
against the local Rust server. The observer decodes the response for
assertions and forwards the original bytes.

Xvfb with XTEST exercised tab transfer and command bar and sidebar input
on Chromium, WebKitGTK and Ladybird. The generic runs for the latter two
did not include the engine activation step. Keep their matrix cells under
review. A separate WebKitGTK run at 2× verified activation, geometry,
find and Ctrl-T from page content. In Chromium and WebKitGTK, Ctrl-Z
returned four archived tabs after leaving the editor. On Ladybird the
Undo button worked but the engine still consumed Ctrl-Z over the page.

An isolated Sway compositor without DISPLAY exercised the Wayland path
at 1.25×. Chromium reported ANGLE on D3D12 with the NVIDIA GeForce RTX
5090 Laptop GPU through WSL. Two test pixels matched after reveal.
Covering the page for three minutes stopped the WebGL frame counter.
A visible neighbour continued without focus. Three 1.9-second compositor
pauses caused no false visibility changes. With the same shell and the
two engine versions, a visible static page used 9.65% and 1.44% of one
core respectively (medians of three 60-second process-tree samples).
Repeat on a native Linux driver before drawing hardware conclusions.

### Windows 11 x64

The stock x64 shell was cross-built and checked for PE architecture and
hashes. In the isolated service session its swap chain failed with
`0x887A0022`. A test-only offscreen D3D11 build at `037dcddfa` passed
window creation and sidebar hide/show. After WM_CLOSE, all eight
instrumented documents released their streams and the job emptied.
These checks do not verify DWM presentation, page acceleration, real
pointer input or final-build latency. No ARM64 timing run was made.

## Local installation checks, 2026-12-22

The shell came from `1cf11ad67`, version 0.5.15 (37). Compare binary hashes
when reinstalling this build over an earlier copy with the same version.

* On macOS 26.7.1 arm64 the signed app passed 15 Chromium, nine WebKit and
  nine Ladybird smoke checks on isolated profiles. After replacement the
  main process loaded the installed GPUI library and Chromium framework.
* On Windows 11 x64 the regular build ran in the interactive desktop
  session. An isolated window showed the title set by a local page's
  JavaScript and closed cleanly. The Start menu shortcut then opened a
  responding window with the expected shell DLL.
* On Ubuntu 22.04 under WSL2, Chromium, WebKitGTK and Ladybird loaded the
  same local page from the address field on Xvfb. Ctrl+L reopened the field
  and Escape closed it. The headless service responded after replacement.
  On Ubuntu 24.04 in a Linux VM on Apple silicon, Chromium passed the same
  input check under Sway without XWayland. This used x86_64 emulation.

### Linux Ladybird across CPUs

The Linux build of `e73588885f` on an Intel Core Ultra 9 275HX started on
an AMD EPYC Genoa guest under KVM, then WebContent died with `SIGILL` on
the first page. The faulting instruction in `liblagom-web.so.0` was the
VEX encoding of `vpmadd52luq`. Checking the host version alone missed it.

To exercise the regression, run `script/ladybird_linux.sh build` in a tree
previously configured with `LADYBIRD_BASELINE_CPU_TARGET=OFF`. Check that
both C++ and Rust target x86-64-v2, package the result, then load a local
page on the second CPU. Verify its title changes from JavaScript and that
a request from the first animation frame reaches the local server.

With the portable build, both checks passed on the same KVM guest. All
335 package files matched on WSL2 and the guest. On WSL2, the standalone
host also completed regular and private downloads after focus moved to
another page.

The Linux arm64 VM retained Chromium only. In a separate Ladybird probe
under Rosetta, RequestServer failed to start. Launching the x86_64
helper by path worked, but `execveat` with `AT_EMPTY_PATH` and a
close-on-exec descriptor returned `ENOENT`. The guest's stock x86_64
loader reproduced the failure. The same descriptor test passed with
the native arm64 `/usr/bin/true`.

### Wayland popovers and Settings (2026-12-22)

Ubuntu arm64 VM, x86_64 shell under Rosetta, Chromium, private Sway
session with a 1360 × 850 headless output at 1×. XWayland, window
borders and application-specific floating rules were off. Input came
from a WayVNC client and a virtual keyboard. The executable SHA-256
started with `c6e3725768ed` before and after the run.

| Action | Observed result |
| --- | --- |
| Open Settings with Ctrl+, and switch to Chat | One 684 × 650 floating window centered over a 1360 × 850 browser |
| Close with the title bar button, Ctrl+W and Ctrl+Shift+W on separate opens | Only Settings closed each time |
| Type `ru` in App Language, then press Escape | Only Русский matched, Escape returned to Settings |
| Open Site Control Center, pause over its opener, move straight to the bell, then to the moon | No tooltip before entry, then Notify Me and Dark Mode for This Site. A second press on the opener closed the panel |
| Open Edit Theme Color from the Space menu, select green and click the page | The Space changed color, the editor closed and the page kept its width |
| Open the Space icon picker and the + menu | Monochrome glyphs were visible on the dark panel. The New Easel and New Chat labels cleared their shortcuts |

For each popover, check the compositor tree as well as the screenshot.
Only Settings should add a toplevel. Opening a popover must leave the
browser rectangle unchanged. Check the first pointer entry directly
over the bell since moving across a different button first can mask
a stale hover inherited from the parent.

### OpenArc 0.6.0 (40) release checks · 22 December 2026

These checks cover [v0.6.0-40](https://github.com/levochkaa/OpenArc/releases/tag/v0.6.0-40).
The local release report in `research/launch-060/runs.json` records individual observations
from screenshots, package checks and logs. Generate its CSV with the command above.
The Windows ARM64 guest ran on Apple silicon. The Linux processes ran on x86_64 under
WSL2, with virtual displays and software composition.

| Environment | Action | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, isolated Chromium | Install Google Docs Offline, check the heading and the confirmation, then return to the store | The heading and actions fit. The confirmation stays onscreen but still names Chromium. The store removal button names OpenArc. |
| macOS arm64, Chromium, background test | Request an extension popup via `action.openPopup()` | Failed with `Could not find an active browser window`. 1Password opened from its toolbar icon. Unlocking a locked vault from a password field was not verified. |
| macOS Universal | Verify four disk images, signed apps and update enclosures | Both CPU slices in the launcher and desktop library. No Intel execution in this run. |
| Windows 11 x64, native, Chromium | Launch the signed payload on a fresh test profile, inspect the Command Bar and press Ctrl+T | Search was already open. Ctrl+T dismissed it. The black surround seen with PrintWindow was absent in the DWM capture. The executable hash stayed unchanged. |
| Windows 11 ARM64, QEMU/HVF, Chromium | Install silently, update with the same installer, open a local HTML file via OpenArcHTML, reload, quit and uninstall | All 487 files matched on each install. Script output changed on reload. Quit and uninstall returned zero. The profile and an untracked file survived. No upgrade from an older version in this run. |
| Windows trust, x64 host | Check each installer's executable files and libraries, including its uninstaller | Windows accepted 115/115 x64 and 21/21 ARM64 files. Certum signed and timestamped 107 and 18 respectively. Dependencies retained their valid signatures. |
| Ubuntu 22.04.5 x86_64, Xvfb, extracted AppImage | Open `openarc://settings/help` through Ctrl+L | The About page showed OpenArc 0.6.0. |
| Ubuntu 22.04.5 x86_64, Sway headless, pixman | Click New Tab, press Escape, then Ctrl+T with the mixed display environment | The compositor reported xdg_shell. Both inputs opened search and the process stayed alive. This does not cover a physical GPU. |

### Extension actions after 0.6.0 (40) · 22 December 2026

These checks used a local Developer ID build on macOS 26.7.1 arm64 with Chromium 160.0.8195.45.
The application, shell and engine hashes were unchanged after the run. They do not describe the published build.

| Action in an isolated profile | Result |
| --- | --- |
| Click a page button that asks an MV3 service worker to call `chrome.action.openPopup()` | The installed version rejected the request even in the foreground. The local build opened the panel in the foreground and rejected the same request in the background. |
| Open a popup without a doctype, wait for the last size measurement and press Escape | The window stayed at 320 × 229 points. The popup did not receive the shell's fallback tab details. Escape closed it and left the page open. |
| Run `extension-popup` in a background copy | The extension API rejected the inactive window. The toolbar action opened twice, reported the selected page each time and dismissed on Escape. |
| Install Google Docs Offline and 1Password from the Chrome Web Store | Both confirmations named OpenArc. 1Password opened its setup page. A signed-in vault and the inline Unlock button were not exercised. |

The Intel Mac, Linux x64 and Windows x64 Chromium engines compiled and packaged on the Linux build
host. These are build checks only. On Windows ARM64, the changed install dialog compiled with
`target_cpu = "arm64"`. The Windows volume had 7.9 GiB free, so the ARM64 engine was not linked or packaged.

### Extension side panels · 23 December 2026

macOS 26.7.1 arm64, Developer ID build, Chromium 160.0.8195.45, isolated profiles.
The launcher, desktop library and engine hashes matched before and after the checks.

| Action | Observed result |
| --- | --- |
| Press Claude 1.0.121 in the extensions menu with tabs on either side, then show chat | Claude's login screen opened between the page and chat. Header and content pixels matched, with four rounded outer corners. The close button left chat open. A signed-in conversation was not tested. |
| Switch toolbar styles while Claude stays open | With the OpenArc toolbar visible the title and close button aligned with the toolbar and both cards started at 44 pt. With the toolbar hidden or styled by the page, the header joined the panel. Verified with tabs on both sides. Background sampling can lag the first paint. |
| Click pinned Claude on a French page and switch toolbar styles in build 40 | Reload, Copy Link, Claude, Translate, Site Control Center, Split View and Close Side Panel each measured 32 × 24 pt in the page-colored toolbar and 28 × 28 pt in the OpenArc toolbar. The icons stayed centered when switching styles with Claude open. Clicking the cross closed Claude and left the page open. |
| Reopen Claude, then select a different tab | The tab-specific panel closed. The manifest-only test extension stayed open across tabs and closed on a button press. |
| Run `extension-side-panel` | A self-closing popup left no empty window. The worker set a per-tab URL, the panel messaged its tab and the worker closed it twice. The light fixture's header matched its page. |
| Run `extension-popup` | Both openings reported the correct active tab and Escape closed the popup. No 1Password vault was unlocked. |

The Windows x64 and Linux x64 engines compiled and packaged on the Linux host. The panel UI was only exercised on macOS.

### Microsoft Store package and editions · 23 December 2026

The package is 0.6.0 (40) as `1.6.40.0`, signed with a test certificate for these runs. The Windows ARM64
guest is QEMU/HVF on Apple silicon, without a network. The Linux checks ran under WSL2.

| Environment | Action | Result |
| --- | --- | --- |
| Windows 11 ARM64, QEMU/HVF, arm64 package, Chromium | Install, start, open pages, update to a newer build, remove | Starts and draws pages, with the renderers in Chromium's sandbox. The update keeps the profile. Removal deletes it. |
| Same | Run a userscript, approve and run a plugin with storage and secrets, `openarc` commands from PowerShell | All passed. The REPL answered 12 of 12 calls. The config folder is the one Settings names, in `LocalCache`. |
| Same | Ask for a plugin's approval with the command bar open | The question stays in front. Before 26aac367e it closed with the command bar. |
| Same | Site notification, jump list, Set as Default Browser | The notification comes from OpenArc. The jump list has its icons. Windows took OpenArc as the default browser. |
| Same guest, x64 package | Install, start, open pages | Emulated only. Pages open. The REPL's JavaScript host timed out, as in an unpackaged x64 copy there. |
| Same guest, arm64 installers | Install the Chrome edition, pick another edition from the same build, then Edge WebView2 to Chrome in Settings ▸ General ▸ Edition, uninstall | Restart and Update put the chosen edition in place both ways, removed or added the Chrome engine and restored the tab. Uninstalling left no program files, registry entry or Start menu item, and kept the profile. |
| Same guest, x64 installers | Edge WebView2 to Ladybird from the same build, then the page's shortcuts, uninstall | Emulated only. Ladybird took over and drew the restored tab. Ctrl+T opened the command bar from the page. Ctrl+, did nothing with the page focused and opened Settings from the sidebar: that Ladybird was d43b0f6e4, older than the host that returns keys the page declines (92522508f). It has been rebuilt since, see the rows below. |
| Same guest, x64 Full and Chrome installers | Skipped | Packing was stopped to save time. They install through the same script as the other two. |
| Ubuntu 22.04 x86_64, Xvfb, Ladybird rebuilt at e73588885 | The scenario's 48 Ladybird steps: switch from Chromium and back, History, find, passwords, dialogs, permissions, downloads, blocker, fullscreen, input method, drops, controls, menus | All passed. Three History steps failed at first because the check clicked the sidebar, which takes the keyboard from the page's search. |
| Same | Ctrl+, twice with the page focused | The page gets the first press. The second one, which it declines, opens Settings. |
| Windows 11 x64, native, Ladybird rebuilt at e73588885 | The same 48 steps, and Ctrl+, twice | All passed. Going back to History with Alt+Left failed at first because Ladybird does not see Alt in the check's posted keys. The step now uses the system's keyboard. |
| Windows 11 x64, native, the x64 package's files unpacked | Site controls, command bar and sidebar in all 50 languages | Labels fit and letters keep their tails. Seven languages' site controls had shorter texts written for them, and one-line labels cut the tails off letters before 52c7bbd18. |
| Windows 11 x64, native, x64 package | Skipped | Windows accepts the test certificate only with Developer Mode, which was off. |
| Windows App Certification Kit | Skipped | Not run. Partner Center validated the upload. |
| Ubuntu 22.04 container | `apt install` openarc, then openarc-full, openarc-webkitgtk and openarc again, then remove | Each took the other's place, with its own engines, the repository file and the setuid sandbox helper. Removal left nothing in `/opt`. |
| Fedora container | The same with dnf | dnf refuses another edition without `--allowerasing`, and swaps it with it. |
| Ubuntu 22.04 x86_64, Xvfb, AppImage | Chrome to Full and Full to WebKitGTK from the same build | Cancel kept the running image. Restart put the chosen edition in its place and restored the tab. |
| Linux AppImages | Check each `.zsync` | The hash, length and address of all four match their image. |

### A still page beside a sliding sidebar · 24 December 2026

Chromium 160.0.8195.45 with embed table 22, built at e87ce00b6.
A strip at the page's right edge was measured in every captured frame while the sidebar went and came back.

| Environment | Action | Result |
| --- | --- | --- |
| Ubuntu 22.04 x86_64, WSL2, Xvfb, Chromium | Hide and show the sidebar | The strip stayed at 1295 to 1335 px in all frames. Before, it went from 1295 to 1077 px and back. |
| Same host, headless Sway, Chromium | The same with and without New Chat | The right edge stood still with the chat open. Without it the edge went from 1535 to 1550 px only because the page's scrollbar goes. |
| Windows 11 x64, native, Chromium | The same with and without New Chat | The strip stayed at 1953 to 2013 px, and at 1356 to 1416 px beside the chat. One frame was 3 px off when the chat closed. Before, it drifted 9 to 12 px, and up to 48 px beside the chat. |
| Linux and Windows | OpenArc, page-colored and developer toolbars, sidebar on the right, an extension's side panel | The far side stood still. The panel came from the test extension. Claude's was not run. |

| Environment | Run | Result |
| --- | --- | --- |
| Windows 11 x64, native, Chromium, 669f37c35 | Full scenario | 445 of 452. Two Korean input steps need an input method the laptop does not have. Two site settings steps looked for the panel's old title. `keys-ctrl-w`, `keys-ctrl-shift-t` and `download` failed. |
| Same, 330b0a51b | The failed steps again, without the input method's | All passed but `download`. The command bar closed before Return, as it does when another window comes to the front. The pointer showed somebody at the laptop minutes later, so that is the likely cause. The same download worked five times out of five, Ctrl+W 40 out of 40 and Return in the command bar 30 out of 30. |
| Ubuntu 22.04 x86_64, WSL2, Xvfb, 669f37c35 | Full scenario | 435 of 439. Three key steps failed: a page hidden with the keyboard in its window left X11's keyboard with no window. The slide step failed on a loaded host. |
| Same, 330b0a51b | Full scenario, stopped early | The first 342 steps passed, the slide among them. The key steps passed in a run of their own, and History took the keyboard 40 times out of 40. |
| macOS 26.7.1 arm64 | Shell tests, build, test suite | 829 shell tests, the build and the suite passed. |

Skipped: the Windows ARM64 and Intel Mac engines were not rebuilt from this state. Slides were not measured in
WebView2, WebKitGTK and Ladybird, whose pages still fill the holder as before.

### Faster scenario runs and `openarc ui` journeys · 24 December 2026

| System | Build | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Chrome engine, background steps | `1b967a351` with the lanes, Debug | 576 steps in 7.2 min, none failed, the 24 journeys among them; 10–12 min while other work loads the Mac |
| Linux x86_64 under WSL2, Xvfb without a window manager | `ed51cf046` | stopped at step 225 after 8.2 min (median 1.2 s a step, 6.7 s on 17 December), 21 failed; 7 of 24 journeys |
| Windows 11 x64 | none | not run |

- The Mac run left out 132 steps: those for the real pointer or the active window, `sync` and `share`.
- A later full run on the Mac, at `8b758c0b3`: 576 steps in 8.1 min, one failed. The find bar read 2/2 because `ui fill`
  typed letter by letter into a field that searches on each change. It now enters a line at once, and the step passes.
- `script/ui_journeys.py` and the smoke test now open their copy on a virtual display. With the main display watched
  every 30 ms, none of the copy's windows showed there: 24 of 24 journeys (44 s), 24 of 24 with the system's presses
  (137 s) and five smoke checks.
- The Linux failures were `permission` and `password` commands refused, since the prompts are windows of their own
  there (fixed in `a68df23a3`). The run stopped at `page-menu-capture-image`: the engine laid out on the host is older
  than its fix, `a45068fe4`.
- The Mac app was also built once with the prompts and the command bar in windows of their own and without the
  system's window order, as on X11. With the fixes up to `8b758c0b3`, 24 of 24 journeys passed there, and both prompts
  took their answers. That stands in for neither system.
- Not verified on Linux and Windows: the journeys and the prompts with these fixes, the steps after
  `page-menu-capture-image`, the journeys with the system's pointer (`person-j-…`), and every step on Windows.

### The window's own title strip and Settings' sidebar · 24 December 2026

| Where | Checked | Result |
| --- | --- | --- |
| Windows 11 x64, native, 150 %, real pointer and keyboard | Strip in every layout: sidebar left, right, hidden and floating, both toolbars, chat, incognito, an inactive window | The caption buttons stay flush with the corner; the page starts under the strip. |
| Same | Minimize, Maximize and Close, a right and a double click on the strip, Close from the screen's corner while maximized, F11 | Windows' tooltips, snap layouts and window menu come up. A second tooltip of the shell's own lay under Windows' one, and one stayed on the screen after F11, before this build. |
| Same | The app's menu, a submenu by pointer, Escape twice | The first Escape closes the submenu, the second the menu. |
| Same | More in Site Control Center | The menu stays with its card behind it. Escape closes one, then the other. |
| Same, engine rebuilt with `extension-post-install.patch` | Install uBlock Origin Lite from the Chrome Web Store, then close the window by its button | No dialog off the screen. The window closed and no process stayed. |
| Ubuntu 22.04 x86_64 in WSL2, headless GNOME Shell 42.9, native Wayland, 100 % | The same strip, menu, tooltips, moving, resizing from an edge, maximize, minimize, F11, close | All worked. Pointer and keys were Clutter's virtual devices. Software rendering. |
| Same | Settings ▸ General ▸ Open at Login on and off | `~/.config/autostart/openarc.desktop` appeared and went. No sign-in was made to see it start. |
| KDE and other compositors that draw a title bar, 200 % on Wayland, Windows ARM64 | Skipped | No such session here; the ARM64 engine was not rebuilt with the patch. |

### The scenario in four lanes · 25 December 2026

| System | Mode | Result |
| --- | --- | --- |
| Linux x86_64 under WSL2, Chrome engine, Xvfb without a window manager, Debug | four copies side by side | 423 of 423 in 4.0 min, `notify-me-clicked` only when played again; the steps take 13.0 min one after another |
| Windows 11 x86_64, 150 %, Chrome engine, Debug | four copies side by side, then 113 pointer steps in one copy | 427 of 429 in 12.5 min, seven of them only when played again; the steps take 18.5 min one after another |

- The Windows run was played on the build with the split focus and site controls fixes, `devtools-handle-dragged` and
  `j-split-sidebar-row-with-chips` failed in it, and both passed twice in a short run of their own scenes (9 of 9).
- The Mac's scenario already played in lanes; it was not run again.
- Left out: 52 Ladybird steps, and on Windows the 24 journeys with the system's pointer (`--area=person-journeys`).
  Windows on ARM was not run: there is no device.

### Pop-up windows without the system's frame · 25 December 2026

| System | Checked in pictures of the screen | Result |
| --- | --- | --- |
| Windows 11 x86_64, 150 %, Chrome engine, Debug | the + menu, the theme editor and the Boost editor, before and after; Peek and the file viewer after | The box and the line around the + menu are gone. The page no longer shows beside the editors' corners. Peek and the viewer show only their own shadow. |
| Windows 11 x86_64, 150 %, Chrome engine, Debug | Capture… and its card, a tab's menu, site settings, the command bar, before and after; the icon picker after | No shadow of the system's around the captured page. No light band at the sides and bottom of the menu, site settings and the icon picker. The command bar's shadow fades out inside its window: no pale box on a white page. |
| Windows 11 x86_64, 150 %, Chrome engine, Debug | the find bar, Notify Me, the permission prompt, a tooltip, Picture in Picture | Nothing to change. The line around the video is Windows' border of a window of its own. |
| Windows 10, and Windows 11 before 22H2, where the popovers have an arrow and no acrylic | Skipped | No such system here. |

- The folder preview's corners follow the same rule, but the preview did not open from the control file: not seen.
- The settings' language list takes the same path as site settings, and the small window's launcher fills its window:
  not seen.
- `person-create-menu`, `person-window-menu-frame`, `person-site-controls-frame` and `capture-overlay-frame` in the
  scenario look at the window's style: no frame of the system's (passed).

### OpenArc 0.6.2 (48) · 25 December 2026

| System | Mode | Result |
| --- | --- | --- |
| Linux x86_64 under WSL2, Chrome engine, Xvfb, Debug | lanes, then the pointer steps in one copy | 423 of 423, one step only when played again |
| Windows 11 x86_64, 150 %, Chrome engine, Debug | driven from the vps, where no helper starts and an action takes about 5 s | 430 of 435. `nav-click-back-hidden`, `webapp-removed`, `max-summary` and the exit failed on that delay. `whats-new-opened` led to the build 47 page until 0.6.2 was published |
| Windows 11 x86_64, 150 %, Chrome engine, Debug | the disputed scenes again, driven from the Mac with the helper | 56 of 56 in 2.4 min, clean exit |
| macOS 26.7.1 arm64, Chrome engine, Debug, isolated copies | background, no pointer | 585 steps played. Nine failed: seven passed alone, one was a defect of the check and passes since `761d5229` |
| macOS 26.7.1, Release | `script/smoke_test.sh`: Chrome arm64 and x86_64, WebKit arm64, Ladybird arm64 | Passed. `extension-popup` needs a caller with Accessibility and passed from one |

- Skipped on the Mac: 131 steps that need the pointer or the front, and `sync`, whose database image could not be pulled
  on the build host. Skipped on Windows: 52 Ladybird steps and 24 journeys with the system's pointer. No Windows or Linux
  device on ARM.
- Drive the Windows check from the Mac: the vps's key may not forward ports, so notes that show for a few seconds are
  gone before their state is read.

### Ladybird 2026.52.0 and pi 1.12.0, OpenArc 0.6.5 (51) · 26 December 2026

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Debug, isolated copies | `script/smoke_test.sh`, Ladybird | No failure, one warning, seven skips: extensions (three), request blocking, Cast, screen sharing and translation |
| macOS 26.7.1 arm64, Debug, isolated copies | `script/smoke_test.sh`, Chrome | No failure, one warning |
| macOS 26.7.1 arm64, Debug, Ladybird | live, in the background | BBC News, GitHub's sign-in page with typed text, ESPN and a muted video loaded. A session cookie outlived a restart. A `<select>` choice, a `<datalist>` field, `window.print()` and a download worked |
| macOS 26.7.1 arm64, Debug, Chrome | chat with pi 1.12.0 and a stand-in for the model | A page, a chart, a command after Allow and the window list after Allow in This Chat |
| Linux x86_64 under WSL2, Xvfb, Debug | the `ladybird-*` and `chat-*` steps | 53 of 53. `linux_ladybird_clear_check.sh` passed after its clicks moved to Settings ▸ Privacy |
| Windows 11 x86_64, 150 %, Debug | the `ladybird-*` and `chat-*` steps | 60 of 60, three only when played again in one copy |

- The warning on both engines: macOS already had a notification decision for the copy.
- Accessibility: Ladybird's web view gives a link, a heading and a button frames that match the page (read with LLDB).
  The window's own accessibility tree leaves the page out in this build; the next table has the fix.
- Not run: the WebKit engine, a native Intel Mac, a real call in a browser, and Windows or Linux on ARM.

### Hand checks after 0.6.5 (51) and their fixes · 26 December 2026

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, the published Beta in an isolated copy, Ladybird | live, in the background | ESPN's submenus, Yahoo's search, Google Store's carousels, a sign-in saved, filled and kept over a restart, a notification, the microphone prompt's Block, a download, a `<select>` and the colour picker worked. The saved password lacked its end |
| macOS 26.7.1 arm64, Debug with the fixes, Ladybird | live, in the background | Firefox 162 opened the page's Inspector. A call through a public mediasoup server carried synthetic video both ways with headless Chrome, with a SHA-256 fingerprint and simulcast off in the page. A loopback call with a third track added later, played as in the Beta |
| macOS 26.7.1 arm64, Debug with the fixes | `script/smoke_test.sh`, Ladybird | No failure, one warning, seven skips |
| macOS 26.7.1 arm64, Debug with the fixes | `script/smoke_test.sh`, WebKit | No failure, two warnings (notification permission, passkeys in a re-signed copy), eight skips |
| macOS 26.7.1 arm64, Debug with the fixes | `script/smoke_test.sh`, Chrome | 32 passed, one warning. `page-accessibility` failed until the check asked the app for its role, as VoiceOver does; then it passed on all three engines |
| Windows 11 x86_64, 150 %, Debug of 0.6.5 | the window's UI Automation tree, Chrome engine | The page is in it: Windows joins child windows' trees |

- Fixed: the page in the Mac window's accessibility tree; Chrome's hidden window in the app's lists of windows; saved
  passwords, Firefox's Developer Tools and calls through media servers on Ladybird; `openarc mouse scroll` and
  `snapshot` on some pages; Escape in the chat's models list.
- Not run: an Allow of the microphone or camera (macOS asks the person), a meeting in Meet or Teams, VoiceOver's
  speech, and the page in the window's tree on Linux and on Ladybird for Windows.

### The Split View focus ring over the page, and shortcuts on a Russian layout · 26 December 2026

| System | Mode | Result |
| --- | --- | --- |
| Linux x86_64 under WSL2, Chrome engine, Xvfb, 100 %, Debug | `window`, `split-ring`, `split-ring-separated`; a pane and a tab held over another pane | 3 of 3. The drop outline goes round the pane or its half |
| Windows 11 x86_64, 150 %, Chrome engine, Debug, Russian layout | `window`, three `floating-*-light`, `split-ring`, `split-ring-separated` | 6 of 6 |
| Windows 11 x86_64, 150 %, Chrome engine, Debug, Russian layout | `windows_check.py --split-keys`, with Ctrl+, pressed in the sidebar | 9 of 9. `split-alt-shift-prev` failed before the GPUI patch 0078 |

- Not run: the drop outlines on Windows, Wayland (its pages are part of the shell's own picture), other scales, ARM.

### OpenArc 0.6.9 (57) · 27 December 2026

These checks cover [v0.6.9-57](https://github.com/levochkaa/OpenArc/releases/tag/v0.6.9-57).

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Release, isolated copies | `script/smoke_test.sh`, Chrome | 33 passed, one with notes |
| macOS 26.7.1 arm64, Release, isolated copies | `script/smoke_test.sh`, WebKit | 24 passed, two with notes, eight skipped |
| macOS 26.7.1 arm64, Release, isolated copies | `script/smoke_test.sh`, Ladybird | 23 passed. `theme` and `plugins` passed in a copy with a new identity; `notification` did not, as macOS had notifications off for the copy |
| macOS 26.7.1 arm64, Debug, isolated copies | `script/ui_journeys.py` | 184 of 185 with the changed chat journey |
| Linux x86_64 under WSL2, Chrome engine, Xvfb, Debug | lanes | 495 of 524; all 29 failures were journeys |
| Windows 11 x86_64, 150 %, Chrome engine, Debug, Russian system | lanes, driven from the Mac | 493 of 535; all 42 failures were journeys |
| Linux, the same build | `--area=journeys` with the corrected check | 118 of 118, two only when played again |
| Windows, the same build | `--area=journeys` with the corrected check | 114 of 114, two only when played again |
| macOS 26.7.1 arm64, Debug, isolated copies | `parity.py run --area journeys` with the corrected check | 124 of 124 |
| Windows, the same build | `--split-keys`, and `person-sidebar-edge-…` with the system's pointer | 11 of 11 and 5 of 5 |

- No failure was the app's. The check sent the Mac's own lines to Windows and Linux and left the sidebar hidden, other
  Spaces, folders and bookmarks for the next journey; the language journey left the copy in German.
- `LEFT_OUT` in `script/gpui_shell/journeys.py` names the journeys that need the system's own input, with the steps
  that give it.
- Not run: `pages-notification-permission-only-after-site-asks` on the Mac, for the notification setting above; a native
  Intel Mac; Windows and Linux on ARM.

### Chrome's dialogs about extensions · 30 December 2026

[Issue 23](https://github.com/levochkaa/OpenArc/issues/23): the store's install prompt never showed on native Wayland.
Asked for all three dialogs, the builds before the fix behaved so:

| System, before | Install | Permission | Removal |
| --- | --- | --- | --- |
| Linux, native Wayland | not on the screen | not on the screen | not on the screen |
| Linux, X11 | shown | over the hidden window | over the hidden window |
| macOS 26.7.1 arm64, 0.6.0 (40) | not asked | shown | not shown |

With `dialogs-over-page.patch`:

| System | Mode | Result |
| --- | --- | --- |
| Linux x86_64 under WSL2, Sway without XWayland, 100 %, 150 % and 200 %, Debug | `linux_wayland_extensions_check.py` | All three dialogs in the picture, refused with Escape, accepted with the pointer |
| The same at 100 % | by hand: Proton Pass from the Chrome Web Store, a passkey request, a request from an extension's popup | Installed, and its welcome page opened. Both dialogs showed |
| Linux x86_64 under WSL2, Xvfb, Debug | the `extension-…` steps | 17 of 17 with the ones they need |
| Windows 11 x86_64, 150 %, Debug | the `extension-…` steps | 17 of 17 with the ones they need. The step's own picture (`PrintWindow`) has a black frame round the dialog; the screen does not |
| Linux x86_64 under WSL2, Xvfb, Debug | the whole of `linux_check.py` | 538 of 538, five only when played again in one copy |
| macOS 26.7.1 arm64, Debug, isolated copies | `script/smoke_test.sh`, Chrome | 33 passed, `theme` and `plugins` in a copy with a new identity. `notification-after-site-permission` with a note: macOS answered the copy's prompt, the page got no answer |

- Not run: an Intel Mac, Windows on ARM, Linux on ARM and the store's install prompt on the Mac.

### Chrome's device pickers and its question about files · 30 December 2026

Chrome hangs the pickers of USB, serial, HID and Bluetooth devices on its hidden address bar, and the question whether a
site may have the files of its last visit again. Before the fix:

| System, before | Behaviour |
| --- | --- |
| Linux, native Wayland, a site | The picker was open and not on the screen; the page waited |
| Linux, native Wayland, an extension's page | Refused at once, without a picker |
| macOS 26.7.1 arm64 | The picker and the question about files stood over the sidebar, not over the page |

With `prompts-over-page.patch`:

| System | Mode | Result |
| --- | --- | --- |
| Linux x86_64 under WSL2, Sway without XWayland, 100 %, 150 % and 200 %, Debug | `linux_wayland_extensions_check.py` | USB, serial and HID from a site and from an extension's page, and the question about files, over the page; Escape answers. The dialogs about extensions pass as before |
| Linux x86_64 under WSL2, Xvfb, Debug | `--area=extensions,permissions,dialogs,engine,find` | 74 of 74 |
| Windows 11 x86_64, 150 %, Debug | the same areas | 85 of 85, with Bluetooth and the question about files |
| macOS 26.7.1 arm64, Debug, isolated copies | `smoke_test.sh --only device-pickers` | USB, serial, HID and Bluetooth, the last without macOS's leave for the copy |
| The same | by hand: the question about files, for a file dropped on the page | Over the page; Allow this time gave the file back |

- Web Bluetooth is off in Chrome on Linux. The checks refuse the pickers; no device was connected through one.
- Not run: Windows and X11 before the fix, an Intel Mac, Windows on ARM, Linux on ARM, X11 for the question about files
  (the desktop portal there shows no dialogs).

### The question before a file over plain http (2026-12-30)

Chromium 160.0.8195.45 with embed table version 23, Debug shells.

| System | How | Result |
| --- | --- | --- |
| macOS arm64, an isolated copy | A server on the local network, the sheet pressed through accessibility | Cancel and Copy Link left no file, Download saved it; a file from 127.0.0.1 asked nothing |
| Ubuntu 22.04 x86_64 on WSL2, Chrome on Xvfb | `linux_check.py --area=downloads,dialogs,menus` | 56 of 56 |
| Windows 11 x86_64, 150 % | `windows_check.py --area=downloads,dialogs,menus` | 56 of 56 |

- The first Windows pictures showed Chrome's own download list over the page, at every download: the layer for Windows
  and Linux never set `g_downloads_ui_off`. It does now.
- Not run: Windows and Linux on ARM, whose engines were not rebuilt; an Intel Mac; native Wayland.

### Ladybird 2026.53.0, OpenArc 0.6.14 (66) · 30 December 2026

These checks cover [v0.6.14-66](https://github.com/levochkaa/OpenArc/releases/tag/v0.6.14-66), first a Beta, stable the same night.

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Release, isolated copies | `script/smoke_test.sh`, Ladybird | 26 passed, one warning; extensions, request blocking, Cast, OpenArc's screen share picker, devices and translation skipped |
| The same | `script/smoke_test.sh`, Chrome and WebKit | 35 and 24 passed, one and two warnings |
| macOS 26.7.1, the Release's Intel slice under Rosetta | `script/smoke_test.sh --engine ladybird --arch x86_64` | No failure, one warning |
| macOS 26.7.1 arm64, Debug, Ladybird | live, in the background | Middle click and the menus of links and images, downloads into the chosen folder, a `<select>`, the colour panel moving between two tabs, a 200 KB value in IndexedDB, an alert from a page in full screen |
| Linux x86_64 under WSL2, Xvfb, Debug | `linux_check.py --area=ladybird`; `check_downloads.py` on the packaged host | 49 of 49; 2 of 2 |
| The same | `linux_ladybird_clear_check.sh` | Passed: cookies and storage went, the rest stayed |
| Windows 11 x86_64, 150 %, Debug | `windows_check.py --area=ladybird` | 56 of 56, four only when played again in one copy |

- The warnings: no macOS request for notifications to compare with, and passkeys in a re-signed copy.
- Fixed on the way: the alert that notifications are off held the main queue until it was answered, on every engine; a
  link opened in a new tab from a Ladybird page went nowhere; the window stayed in full screen after a dialog.
- An alert of a frame stays until it is answered when the page takes the frame out but its process lives on.
- Not run: a shared screen, a call, a subdomain of a site without the blocker, a native
  Intel Mac, and Linux on Wayland.

### Ladybird 2026.53.1, OpenArc 0.6.19 (72) · 2 January 2027

These checks cover [v0.6.19-72](https://github.com/levochkaa/OpenArc/releases/tag/v0.6.19-72), a Beta.

| System | Mode | Result |
| --- | --- | --- |
| macOS 26.7.1 arm64, Debug, isolated copies | `script/smoke_test.sh`, Ladybird, Chrome and WebKit | 26, 35 and 24 passed, one, one and two warnings |
| macOS 26.7.1 arm64, Release | `script/smoke_test.sh`, Ladybird and Chrome | 26 and 35 passed, one warning each |
| macOS 26.7.1, the Release's Intel slice under Rosetta | `script/smoke_test.sh --engine ladybird --arch x86_64` | 26 passed, one warning |
| macOS 26.7.1 arm64, the Full edition signed with Developer ID, Ladybird | live, in the background | A sign-in saved and filled, YouTube playing on through four changes of quality (0.6.14 stopped at the first), a download from another site with its `Lax` cookies and without its `Strict` ones, a download that outlives its page |
| Linux x86_64 under WSL2, Xvfb, Debug | `linux_check.py --ladybird`; `check_downloads.py`; `linux_ladybird_clear_check.sh` | 612 of 616, the other four when played again; 2 of 2; passed |
| Windows 11 x86_64, 150 %, Debug | `windows_check.py --ladybird` | 641 of 645, three of the other four when played again |
| macOS, Linux and Windows | `script/quick_tests.py` | 6357 passed |

- The warnings: no macOS request for notifications to compare with, and passkeys in a re-signed copy.
- The fourth step on Windows expected an empty clipboard, and the laptop's is the person's: the journey plays in memory
  alone now.
- Chrome's engine for Windows was built again for the input method fix of 31 December; the Mac's and Linux's are those
  of 0.6.14.
- Not conclusive: Widevine in a fresh profile, which answers "not supported" in 0.6.14 too.
- Not run: a PC whose certificates a company manages, a site whose certificate Windows disallows, calls, a native Intel
  Mac, Windows and Linux on ARM.

## Chinese input on Windows

On 2026-12-31, on Windows 11 x86_64 (26300) at 150 % with Microsoft Pinyin added for the check and removed after it. The
keys were the system's (`keybd_event`), `nihao` and Space, then Shift and Win+Space between Russian, English and Chinese.

| Build | Where | Result |
| --- | --- | --- |
| 0.6.14 (66), Ladybird edition | Page field | Plain letters. Win+Space stopped at the second press |
| 0.6.14 (66), Ladybird edition | Command bar | Composed. The candidates were missing or out of place at first |
| 7219b1e29, Chrome engine | Page field | 你好 came, composed in a window at the screen's corner |
| 7219b1e29, WebView2 | Page field | Composed. Win+Space stopped at the second press |
| With the fixes, Ladybird and Chrome | Page field, command bar, find bar, Settings search | Composed in the field, candidates at the caret |
| With the fixes, Ladybird and WebView2 | Page field, Win+Space five times after each fresh start | 20 of 20 |

`windows_check.py --area=ladybird` passed 56 of 56, five only when played again in one copy. Not checked: Japanese and
Korean input methods, two input methods of one language, Windows on ARM.
