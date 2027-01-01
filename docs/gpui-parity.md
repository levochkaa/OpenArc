# GPUI parity

The [GPUI shell](gpui-shell.md) is OpenArc's interface on macOS, Windows and Linux. The Mac app's earlier AppKit
interface was its reference for layout, input, visual states, and animation timing
([animations.md](animations.md) records its timings); its code is gone
([appkit-ui.md](appkit-ui.md)). The loop below plays its scenario on the shell alone. Windows and Linux use GPUI with
platform-specific shortcuts, input, and menus.

The [Chrome engine](chrome-engine.md) is the default on every desktop platform. Check the same scenarios with
Ladybird and the platform web view where available, using WebKit on macOS, WebView2 on Windows, and WebKitGTK on
Linux. Record unsupported cases and missing hardware separately from passing checks.

## The loop

`script/gpui_shell/parity.py` plays one scenario on the Mac's GPUI shell and checks each step:

```sh
script/gpui_shell/parity.py prepare .build/xcode/Build/Products/Debug/OpenArc.app   # copies and profile fixture
script/gpui_shell/parity.py run                       # every step, in several lanes at once
script/gpui_shell/parity.py run sidebar-hide next-space   # these steps, after the ones they need
script/gpui_shell/parity.py run --area tabs,settings  # these areas' steps (--list prints them and plays nothing)
script/gpui_shell/parity.py run --accept              # keep this run as the reference
script/gpui_shell/parity.py slowest 20                # where the last report's slowest steps spent their time
script/gpui_shell/parity.py stop
```

**A full run and a short one.** While working on a change, play the steps of what it touches; a full run belongs
before a release and after a change that reaches everything. The scenario is divided into scenes
(`script/gpui_shell/scenes.py`, `desktop_scenes.py` for Windows and Linux): a run of consecutive steps that starts
from the fixture or from the scenes it names, with the areas it belongs to. Named steps and `--area` bring in the
rest of what they need up to the last one asked for, so a step on its own finds the state it finds in a full run. A new
step goes into the scene it continues, or into one of its own; `test_scenes.py` fails when a step is in none or a scene
names what is gone.

**Lanes.** A full run on the Mac plays the scenes that do not depend on each other side by side, in five copies of
the app (`--lanes`), each with its own bundle id, profile, pasteboard, pages, sockets and display. A lane takes the
next scenes whenever it is free, the longest first, so all end within a minute or two of each other. A run of up to 40
steps takes one lane. The report is one, in the scenario's order. Input goes to a process and captures read a window,
so the lanes do not get in each other's way. `--skip sync,share` leaves steps out by name, for a host that is
away, and the report says so.

**Stillness and pictures.** `parity/still.swift` runs for the whole run and reads a window's pixels, and those of the
windows attached to it, from the window server, in some 50 ms a picture. A step's picture waits until those stay the
same for 0.75 s. The picture is what `screencapture -o -l` writes, pixel for pixel; one with a popover, whose
material only the system can draw over what is behind it, comes from ScreenCaptureKit. `screencapture` itself takes a
second and more on a busy Mac and refuses when several lanes ask at once. Before that wait a step still pauses for its
`settle`, up to when what it shows late would have come: a picture alone does not say that nothing more follows.

**The person's menu bar.** While the person works in full screen and points at the top edge, macOS slides the windows
of every display down by the menu bar's height, the lanes' too. A window no one sees on each lane's display
(`Beacon` in `still.swift`) tells: pictures, places and clicks wait until the screens are back, and a step that failed
while they slid plays again at the end, marked `played_again`.

`results.json` has each step's seconds and the phases they went to: `wait` (the step's pause and conditions), `still`,
`capture`, `helper` (accessibility, keys), `comparing`. The run ends with a line of its total and median.

For Release timing, pass `--bundled-shell` to both commands. This keeps the library that shipped with the app
in the isolated, re-signed copy. The run checks it against the prepared binaries and saves SHA-256 hashes of
the executables, libraries and engines before and after playback. A mismatch stops the run.

```sh
script/gpui_shell/parity.py prepare .build/local-release/OpenArc.app --bundled-shell
script/gpui_shell/parity.py run sidebar-hide sidebar-show --bundled-shell --out /tmp/openarc-release-motion
```

It compared the AppKit interface and the shell side by side until the AppKit interface stopped starting; the
measurements below (**Where it stands**, the inventory) are from those runs. Now:

- **One isolated copy of a built app**, with its own bundle id, defaults and profile suffix (`OpenArcParityGPUI.app`,
  `parity-gpui`). It runs the Chrome engine and starts in the background with `--no-activate` through
  LaunchServices, as the smoke test's copy does ([smoke-test.md](smoke-test.md)), with the solid chrome background:
  the blurred one shows whatever lies behind the window (`window-blurred` starts it again with it on). Lev's OpenArc
  is never touched. A second copy, the peer (`OpenArcParityPeer.app`, `parity-peer`), starts only for the steps two
  clients of one account take (`sync`): it makes what the run's copy then pulls.
  The account steps open Sign In with Email before entering the test address. The isolated copy allows its CLI
  to set up the fixture and check the synced tabs. At `agent-consent` the runner turns off automatic approval
  in that copy, checks for the prompt and chooses Allow. The later agent steps use that approval.
- **One profile fixture.** `prepare` writes it with the copy's agent interface (`openarc open`, `pin`,
  `space new`) and the shell's control file (Tabs ▸ New Folder…'s action): two Spaces, two pinned and four temporary
  tabs on local pages (`script/gpui_shell/parity/pages`, served on `openarc-parity.localhost:47731`: `localhost` and
  `127.0.0.1` would put them in Developer Mode), an empty folder, two Favorites and the page a first launch opened,
  the last three written into the session's database. Each `run` copies the fixture's session into the copy's
  profile. A restored tab gets a new id, so steps find rows by their title. `linux_check.py` and `windows_check.py`
  take the same fixture.
- **One scenario.** `SCENARIO` in `parity.py` lists the steps. A step presses a control by its accessibility
  identifier, sends keys or types, then waits, checks what the window shows (a control is there, a window opened, a
  switch is on: a failed check is the step's `…_problem`) and captures the window. The shell names its controls
  through GPUI's AccessKit support (`browser.sidebar.tab.<id>`, `browser.site.back`, `browser.sidebar.new-tab`);
  AccessKit maps the identifiers to UI Automation's `AutomationId` on Windows and AT-SPI on Linux, so the scenario
  carries over to those systems.
- **The reference.** `run --accept` keeps the run's pictures and facts (a menu's items, a window's frame, the
  commands the agent lists) in `~/Library/Caches/OpenArcParity/reference`, outside the repository: hundreds of
  pictures that change with every interface change do not belong in git, and a picture from another Mac's display
  would differ anyway. A later run shows each step's picture beside the accepted one with the pixels that differ
  (more than 24 levels of gray) and their share (`<step>.compare.png`), and reports a fact that changed. A step
  without a stored reference only plays, checks its state and keeps its picture ("played, no reference to compare
  with"). Accept a run after looking at its report; the reference is what the shell looked like then, not a
  specification.
- **Input without focus.** `parity/ax.swift` presses elements (`AXPress`) and posts keys to the process
  (`CGEventPostToPid`), with the Latin character set on the event, so the user's keyboard layout changes nothing.
  A combo that is a menu item's key equivalent presses that menu item, as the key does in an active app; a
  background app's menus get no key events. A `menubar_press` step presses an app menu item by its path
  (`ax menubarpress`). GPUI enables a menu item only for its active window, so the background GPUI copy takes the
  step's `gpui_action` through the shell's control file (`OPENARC_SHELL_CONTROL`, which the run sets) instead. A
  control AppKit gives no identifier, as the theme editor's, is pressed by its label (`ax presslabel`); a GPUI
  control pressed so takes a click at its center unless it answers the press itself, as a swatch on a page out of
  view does.
- **Popovers.** A step with `popup`, or a `menubar_press` step, captures the popover each copy shows: its card
  without NSPopover's shadow margin (13 pt), and where it sits from the window's origin (`popup` in `results.json`).
  `popup_arrow` cuts the arrow a GPUI popover draws inside its window off its picture. A `record_popup` step records
  each copy's window region with all of the copy's windows in it (`frames app:PID:…`), so a popover's open or close
  curve shows.
- **Motion.** A step with `record` captures the window with ScreenCaptureKit (`parity/frames.swift`, up to
  120 frames a second) while the input goes out. Its progress curve shows each window's frames from its state before
  the input (0) to its last one (1), in ms after the input. The curve works for a fade, a slide and a resize alike.
  `<step>.curve.png` plots both curves and `<step>.strip.png` shows the frames every 33 ms. `results.json` has the
  start and end times. ScreenCaptureKit delivers a frame only when the window changes, so a still window has few
  frames.
- **The report** is `~/Library/Caches/OpenArcParity/report/index.html`.

What needs the real pointer (hover, press-and-hold, drag, tooltips, the hover sidebar), and context menus, which
show over the screen and take the keyboard while they are open, are marked `pointer` in the scenario and run only
with `--pointer`: only while nobody uses the Mac. They are skipped unless the run started after a minute without
input on the Mac and no input but the run's own has come since (the input the run posts resets the system's idle
time too, so the run keeps the moment of its own last input). A background window gets no hover from macOS.

Nothing comes to the front unless `OPENARC_PARITY_ALLOW_FRONT=1` is set, as idle time does not tell that nobody
works at the Mac: without it every step that brings a copy forward, moves the real pointer or shows a menu over the
screen is skipped and listed so in the report (the pointer tier, `activate`, steps marked `front`, and those opening
Settings, About or the Task Manager, whose AppKit windows activate the app however it started). The helpers refuse
such input on their own as well (`refuse_front`: Swift scripts that activate an app or post through the system's
event stream, cua-driver's clicks, `ax raiseall`, `pinch`, `showmenu`), and a copy or web app of a copy that comes to
the front by itself during a step gives the front back to the app that had it at once, the step marked
`front_problem`. A step that fails no longer ends the run: it is reported with `run_problem`, and `results.json` is
written after every step.

With `OPENARC_PARITY_ALLOW_FRONT=1` (and `--pointer`) the copies take the front for real: an activation from the run
stays (`BrowserMain.mm` and the display helper undo it only without the variable), panels keep their own style, and
the windows still open on the run's display only. Such a run stops at the first step after someone used the Mac
again, stopping both copies. A copy that was active once keys its main window when it comes back, so the steps that
send keys to a small window or a Peek card click into it first, as a person does. `OPENARC_PARITY_FRONT_CURVES=1`
beside it records each motion step with its copy in front in turn, active and uncovered, both captured inactive
after: the frame-exact curves.

**The run's own display.** A run plays on a virtual display of its own (`parity/display.m`, CoreGraphics' private
`CGVirtualDisplay`, 1600 × 1000 points at twice the pixels), placed so only one corner touches the person's displays
and the pointer does not wander onto it; it goes when the run ends. Both windows are put there, so the popovers,
panels, menus, the small window's launcher, Peek and the video window open there too, and nothing of the copies
shows on the person's screens; captures by window id work there as anywhere. The helper also watches every window of
an app started from the run's folder: one on another display is moved onto the run's, and such an app coming to the
front gives the front back (both named in the step's `screen_problem`; none in a run now). The copies and their web
apps start with `--parity-background` (only honoured beside `--runtime-suffix` or `--web-app-bundle`,
`BrowserMain.mm`) and `OPENARC_PARITY_DISPLAY`, the display's id: for the whole process activating the app does
nothing, the copy handles `kAEOpenApplication` without asking AppKit to activate it, other activation requests are
blocked at `_activateWithInfo:` and reported from launch onward, any actual activation is undone, and
it is an accessory app from before it finishes launching
(no Dock icon after its first moment, no bouncing) whose attention requests do nothing, panels are made without
`nonactivatingPanel` (key inside the copy, where the run's keys go, but never the system's key window while another
app is active, so the person's typing cannot land in one) and stay shown although the app is not active,
`NSScreen.mainScreen` is the copy's window's screen, and a window is made on the run's display, or moved there before
it shows or when an interface moves it off. A click from cua-driver activates a copy for AppKit only (the system keeps
the person's app in front): once that activation is through, the copy is told it is not active, or AppKit would go on
making its next window key as a window closes. The copies never touch the person's clipboard: the process asks
`NSPasteboard` for the general pasteboard (`generalPasteboard`, as AppKit and the GPUI shell's clipboard do, or
`pasteboardWithName:` with the general name, as the engine's clipboard does) and gets a pasteboard of its own,
`com.levochkaa.OpenArc.parity.<suffix>` (the runtime suffix, else the web app bundle's name), the find text one with
`.find` after it. The run reads and clears that one (`parity/pasteboard.swift`, `Copy.pasteboard`) and only counts the
person's: after each step it compares the general pasteboard's change count with the one before. A change with
no key or click of the person's in the 3 s before it puts the step under suspicion, and a second one stops every lane. The steps under suspicion then
play again: one that changes the clipboard each time fails with `clipboard_problem`, and what was left stays unplayed,
as a failure; if none does, someone else copied and the rest plays. Each step also reports what the copies'
`--parity-background` stopped
(`parity-background:` lines in their logs). Steps that opened Settings, About or the Task Manager run again, and
cua-driver's background click is allowed there; window close buttons (`browser.window.control.0`, of the window by its
number, as two windows can share a corner) and Settings' panes are pressed over accessibility (`ax closewindow`,
`ax presstoolbar`), as a click from cua-driver made a copy active for a moment. The pointer tier, and the context
menus, which take the keyboard while open, still need `OPENARC_PARITY_ALLOW_FRONT=1`.

When a test copy runs in the background on the test display, opening a sheet on an inactive app can cause
AppKit to request Dock attention. The copy still blocks every request. It identifies this case only from the
immediate caller in AppKit and records it under `blocked_sheet_requests` in the JSON and HTML reports.
Unidentified callers, explicit app requests, and activation or display events still cause `screen_problem`.

A `menu` step opens a row's context menu in each copy, reads its items over accessibility and closes it with
Escape; the report lists both menus and the items one has that the other lacks. With `choose` it picks that item
instead and compares the windows after (`duplicate-tab`, which opens both menus with cua-driver's right click). AppKit's rows open their menu
through `AXShowMenu`. GPUI's accessibility adapter lists no such action and answers it with success doing nothing,
and a right click posted to the process (`CGEventPostToPid`) never reaches its window, so its rows get cua-driver's
background right click.

### Working one gap

1. Take a row from the inventory below. Read the AppKit code that draws it and its line in
   [animations.md](animations.md).
2. Add the step to `SCENARIO`, and the AppKit identifiers to the GPUI elements it needs. Run it, keep the report
   as the before.
3. Build it in the shell. Logic goes to the Rust core (`Core/openarc-core`); the shell keeps views and view models.
4. Run the step until:
   - its picture differs only where text rendering differs (glyph edges; the two text systems do not rasterize
     alike);
   - its curve starts within one frame of AppKit's, ends within 16 ms of it and has the same shape (overshoot,
     settle);
   - the strip shows the same intermediate frames.
5. Commit with the numbers before and after. Judge timing on a Release build too: Debug stalls more.

The whole scenario runs after each change to shared code, so a fix in one place does not break another.

### Limits of the loop now

- The whole-window difference is coarse: one moved row makes everything below it differ. A landing's curve is
  measured on the sidebar alone (`motion_crop`), as a live page beside it moves on its own; region masks for the
  pictures (sidebar, page, overlay) are next.
- A background copy is occluded. Chromium shows a page that comes out of hiding 1 s late in an occluded window, in
  both copies. Steps that show a page wait for it; a frame-exact page timing needs a visible window.
- Hover, press and drag need the `--pointer` tier, which plays only with the front allowed while nobody uses the
  Mac (below).
- While nobody uses the Mac, the GPUI copy in the background shows a change 0.4–0.8 s late, where it shows it
  within a frame while someone works on the Mac; the AppKit copy shows it at once either way. The code from before
  the tab menu does the same, so it lies in how the idle system paces the background process (Chromium's message
  pump on the main thread, GPUI's display link). A still step therefore captures where each window comes to rest:
  after its pause, until the picture stays the same for 0.75 s (at most 4 s more), which also waits out the
  search engine's suggestions arriving over the network. Steps that record motion are timed from each window's own
  first moving frame. `--mac-free` runs the pointer steps while the owner is away.
- Windows and Linux: a step ends as soon as the window shows what it wants, not after a fixed wait. The state is read
  every 50 ms for up to 10 s. When it is still the one from before the action, it counts only after 0.8 s without a
  change, so a step whose wanted state was already there cannot pass before its action arrived. It has to hold
  through the picture too, and a step that fails keeps a picture of what it failed on. One helper on the host stays for
  the whole run (`host_shell.py` on Linux, `windows_check.ps1 serve` in the laptop's desktop session): it runs the
  commands, watches the screen and keeps the pictures, which come over in one transfer at the end, each checked
  against its SHA-256. `linux_check.py STEP...`, `--area=tabs,settings` and `--slowest=20` work as on the Mac.
  Ladybird's steps are left out unless named, asked for with `--ladybird` or by their area; the summary counts them
  apart from the steps that passed. So are the `person-j-…` steps (below).
  A whole run plays in four lanes: copies of the shell side by side, each with a profile, downloads, sign-ins, control
  file and (Linux) display of its own, on one set of servers. A lane plays whole scenes, the longest first to the lane
  with the least to do, by the last run's times (`step-seconds.json`). Some steps need what the machine has once. The
  scenes with the chat's sign-in, which answers on one port, go to one lane (`one_lane_steps`). On Windows those with
  the system's pointer, front, keyboard layout or screen picker play after the lanes in one copy (`alone_steps`). A
  copy that dies ends only its scene: what its lane had left plays in fresh copies. The scenes of failed steps then
  play once more in one copy, as a step can run out of its time beside the others; the summary's last lines name the
  steps that passed only then and every step that failed. On Linux the lanes' profiles stay in the host's memory
  (`/dev/shm/openarc-check`). `--lanes=1` plays the run in one copy, as runs of up to 40 steps do.
- The regression journeys written as `openarc ui` commands ([regression-journeys.md](regression-journeys.md)) play at
  the end of every platform's scenario in the copy that already runs, a step each (`j-<journey id>`, the area
  `journeys`): the fixture's pinned tabs, favorites and tabs go first, and the steps need nothing from one another.
  Each starts in one empty Space with the sidebar shown and the toolbar hidden: the scenario's Spaces are deleted. A
  journey must leave the interface in English.
  `LEFT_OUT` in `script/gpui_shell/journeys.py` names the ones a system leaves out and the steps that stand in for them.
  On Windows and Linux `--area=person-journeys` plays them once more with the presses and drags of the system's
  pointer (`person-j-<journey id>`); a full run leaves those out, as each press is several calls to the host.
- Linux: `script/gpui_shell/linux_check.py` plays the scenario's steps on the Linux build host (Xvfb, the Chrome
  engine, `parity.py`'s fixture and pages): presses through the shell's control file (`OPENARC_SHELL_CONTROL`,
  `ui/window/control.rs`, as no accessibility API reaches the shell from a script there), which click the control in
  the window as `openarc ui click` does, keys and text through
  the X server, and after each step a check of what the window shows plus a screenshot
  (`~/Library/Caches/OpenArcParity/linux`). All 30 steps pass (2026-12-08): Favorites, pinned and temporary tabs,
  the command bar, a pinned tab away from its page, folders, the pinned section, reload, a slow load, find,
  hiding and showing the sidebar, Spaces, Next Tab, closing a tab, a page with sound, the downloads and the
  Library.
- Windows: the same scenario over UI Automation from `windows_check.ps1`, next to the Mac's AppKit captures as the
  reference; the control file works there too.

## Where it stands

**The first runs with one copy (2026-12-19 and 20, in the background, no `--pointer`).** The whole scenario played
and was accepted as the reference: 682 steps, 130 of them skipped (they bring the copy to the front or move the
pointer), 497 played with no problem and 55 with one. Of those, 16 only name what the background start held back (the
copy asked for attention or tried to come forward: `screen_problem`), and the rest stand in nine groups (Portrait
capture, a note's format bar, an Easel's text menu, Boosts, Peek, Picture in Picture, a split's name, Accounts and
sync), where a step waits on one that was skipped: a menu, a selection or a press that needs the pointer. Those nine
groups (135 steps) were played again on an idle Mac by this runner and by the two-copy runner it replaces: the same 31
steps reported the same problem for the GPUI copy in both, so none comes from the change of runner. The Mac was busy
with builds during the whole-scenario run (the Max steps' `openarc` calls ran into their 60 s limit), so its
pictures are worth accepting again from a run on an idle Mac.

**Today's background-checked fixes under the real pointer, and the steps above 2 % (2026-12-12, 18:30–22:30, fresh
build, `--pointer` with the idle gate, `OPENARC_PARITY_ALLOW_FRONT=1`).** New steps (`POINTER_CHECK_STEPS`): the
`pointer_sequence` kind plays moves, presses, mouse-wheel notches, keys and captures with the real pointer from a point
of an element or the window, and compares each capture (`<step>-<tag>`); `whats_new_open` opens What's New from the
Help menu with the copy in front, or from the command bar. With the real pointer `download-space-preview` rests on the
row in both copies (AppKit's download rows list no identifier: the GPUI copy lends the frame), and
`OPENARC_PARITY_SHELL_BUILT=1` takes the library built last, so a run holds the build host only for its build.

| Check | Result |
| --- | --- |
| A tab row's close button (`close-button-press`) | Hovered, held (darkens), dragged off over the title (lets go), back (presses again), let go off it (nothing closes), clicked (closes): 0.2–0.4 % each. GPUI had pressed nothing on the way back, dropped the hover fill and the tooltip while held, and left the row that slid under the pointer unhovered; fixed (the close button's entry below) |
| Space on a hovered download row | Quick Look over the window in both (`download-space-preview` 0.0 %; AppKit's had never been played with the real pointer) |
| Docked Developer Tools, real clicks and wheel | Docked right after the page menu's Inspect: Computed, Layout, Styles, a node of the tree and Elements act on the first click, the wheel scrolls the Styles pane and back, the tools' close button closes them; docked at the bottom: Console, Network, Elements, Computed, the wheel and the close button. Every step 0.1–0.2 %, the same state in both after each, no freeze (`devtools-click-*`, `devtools-bottom-*`) |
| What's New | Help ▸ What's New in OpenArc and the command bar's command open `openarcbrowser.app/releases/#0.5.12` in a new tab in both (`whats-new-menu`, `whats-new-command` 0.1 %) |
| The answer card with the mouse | Clicked, the article opens in both (`answer-mouse-click` opened 0.1 %); arrows as before. GPUI showed no "Click to open" hint and no press: the card now shows its hint as a button's tooltip and draws in to 0.985 held, as `BrowserInstantAnswerCardView` (hovered 1.2 % to 0.8 %) |

Found and fixed in the shell: an Easel's title of several lines (typed with Return) aborted the app as its row shaped
the title with its line breaks (`row_title`, since the row press of this morning); the row shows its first line, as
AppKit's one-line label. A tab pressed and then dragged past the sidebar kept its page shown, as the press had already
shown it; the page shown before comes back, as `activateSingleDraggedTab` keeps it (`favorites-guide` 81.2 % to
1.2 %). The unloaded pinned Blue showed the tomato icon of the fixture's Red page: GPUI read a missed site icon again
for a few seconds and took a site's icon one of its pages showed in this run (`SITE_SHOWN`), where AppKit's
`BrowserFaviconCache` asks the core once per address (its miss kept by the core) and knows no site's shown icon; rows in
sight now ask the core as AppKit does, rows out of sight ask nothing (`favicons::tab_icon`). Blue shows the plain square
in both, the imported Space's and the folder preview's rows their site's icon in both (`import-sidebar` 0.1 %,
`folder-preview` 1.6 %).

| Step | Before | After | Left |
| --- | --- | --- | --- |
| `command-bar-search-tooltip` | 2.9 % | 2.1 % | GPUI placed the bar on whole points (`anchored` rounds its offset): 0.5 pt right of and below AppKit's centered panel, its divider and rows with it; it now starts at the half point, the field text keeping its place. The field's symbol sat 2 pt low (its 22 pt picture top-aligned in the 18 pt frame `NSImageView` centers it in). Left: AppKit's panel edge draws its outer pixel faint, and glyph edges |
| `about`, `task-manager` | 2.4 %, 3.7 % | 2.4 %, 3.4 % | Both windows sat a point higher: `NSWindow.center` rounds the three quarters below down, the shell rounded the quarter above down (now `windows::centered_in`, also the welcome's). Left: each copy's own name and processes |
| `favorites-first` | 2.8 % | 0.1–0.2 % | |
| `easel-word-selected`, `easel-font-mono` | 2.0 %, 2.0 % | 0.6 %, 0.5 % | In the background, as their steps play (in front the text selection of the copy in front is blue, the other's grey) |
| `link-status` | 2.0 % | 1.1 % | |
| `max-tidy-wave`, `max-tidy-done` | 2.2–2.3 % | 0.6 %, 2.3 % | The model words and groups the tabs afresh in each copy (Kitchen Notes and Travel Journal in another order): content, not layout |
| `easel-fixture-all`, `-nudged` | 2.1 % | 3.8 %, 6.4 % | Open: ⌘A after showing an Easel (the row clicked with the real pointer, or pressed) selects every object in AppKit and nothing in GPUI; ⌘A posted to the window, or after a click on the canvas, selects them (2.1 %). Edit ▸ Select All goes to the first responder (`selectAll:`), apparently the engine's empty page under the canvas, while GPUI's focus is the canvas |
| `easel-page-open`, `-back` | ~3 % | 3.8 %, 4.2 % | The Easel left unselected or unmoved by the step above; `easel-page` itself 0.1 % |
| `new-easel` and the Easel's text steps | 1.7–2.0 % | 0.2–0.6 % | |

The regression run over the scenario's first 78 background steps and `INPUT_STEPS` keeps every step within 1.4 %
(`app-menus`), Max's steps within 1.7 % but `max-tidy-done` (above).

**The page context menu and the steps left (2026-12-12, 04:40–06:00, the same night).** The GPUI copy on the Mac
showed Chrome's own page menu (15 items against AppKit's 11). Its pages now answer the engine's
`chromePage:contextMenuItemsForContext:chromeItems:` as the AppKit tabs do: the items and their order come from the
Rust core (`openarc_core::page_menu`, the layout of `PageContextMenuItems`, so Windows and Linux can take it), the
titles from the Mac app's strings, Chrome running its own items and the shell the core's commands (Open Link in New
Window, Split View, Small Window, Incognito, Search, Search Google for Image, Copy Link to Highlight, Highlight, Save
As, View Source, Translate, Import Passwords, Language Settings; a Peek card's and a small window's links open in
themselves). New steps, run by name: `page-menu` and `page-menu-link` alike item for item, `page-menu-split` (Open
Link in Split View chosen) 0.3 %. Windows and Linux now take the same layout for the menu the shell draws there, with
the Mac app's titles and OpenArc's own items; what their engine has no command for (Look Up, Emoji & Symbols, Speech,
Writing Direction, a player's Loop, Show All Controls and video frames) stays out. Capture Image works on all three:
`PageEngine::download_image` hands the picture over (the Mac engine's `downloadImageAtURLString`; elsewhere the page
draws or reads it, else the shell loads the address), and the capture card shows it centered with its menu across the
page and down the window, as `centeredPictureFrame` (`page-menu-image` alike, `page-menu-capture` 14.3 % to 0.4 %).
`linux_check.py` and `windows_check.py` play the page's, a link's and an image's menu and Capture Image (10 of 10
on each, the 158 engine); the card shows over black there, as Windows' and Linux' engines picture no page for its
gray backdrop, and it lists Send via Messages…, as Capture… does there. With `drag-page-split`, the Favorites' drags and `folder-preview` played as in
the table below, all 45 steps of that run have a result, 44 within 2 % (`easel-fixture-zoomed` 2.4 %, glyph edges).

**The front and pointer steps never played (2026-12-12, 01:45–04:30, fresh build, `--pointer` with the idle gate,
`OPENARC_PARITY_ALLOW_FRONT=1`, `OPENARC_PARITY_FRONT_CURVES=1`).** The 45 steps the run below left out, each in a
group from the fixture with the steps it builds on: the split's and Today's from `split-open` and `new-folder`, the
Easel's from `easel-fixture`, the window moves and zooms from `site-toolbar`, the drags from the fixture, the picks and
the Favorites' drags together, Picture in Picture from its page, the plugins from `userscript`, the share and the area
capture from the welcome, the Peek clicks from their pages; `appearance-light`'s group in front three times. 44 of the
45 have a result, 41 within 2 %. The Mac had no display of its own (closed, no monitor): a run's virtual display is
then the only screen, at the origin, so nothing lands on another display; a macOS privacy prompt another copy raised
stayed open over it all night.

Found and fixed in the shell: a tab a page opens (a link with a target, a drop on a pinned tab's page) went to the end
of Today; it goes under its opener, after the tabs that page opened before, and to the top of Today when a pinned tab or
a Favorite opened it, as AppKit's `placeTabOpened` puts it (`drop-url-page` 1.5 % to 0.1 %, `favorites-empty` and
`-empty-red` 1.6 % to 0.1 %). A tab dragged with Option held (a copy) showed nothing on its drag's start; it shows the
tab as any drag does, as AppKit's `activateSingleDraggedTab` (`drag-copy` 80.5 % to 1.0 %). New Tab, New Note, New
Easel, Next and Previous Space and the downloads did nothing while Settings, the Task Manager or no window had the keys:
GPUI enables a menu item only for the window with the keys. They go to the browser window in front, which takes the keys
without coming forward, as AppKit's menu items reach the main window (`plugin-command-bar` 4.4 % to 0.8 %,
`plugin-toolbar` 4.1 % to 1.4 %, as the browser window then has the keys). In the harness: real-pointer presses whose
points fall on a system prompt (a privacy or keychain prompt, `ax prompts`) are not sent and the step is reported
skipped, as the prompt's buttons are the person's; a pinch or swipe waits until its copy is active and topmost at the
point, as a drag does: the AppKit copy's pinch had gone to the GPUI window over it (`easel-fixture-zoomed` 32.8 % to
2.4 %).

| Steps | Before | After | Left |
| --- | --- | --- | --- |
| `window-move-page-top`, `-page`, `window-zoom-header`, `-margin`, `-sidebar`, `-fill` (and the other window moves) | not played, 100 % | frames match | |
| `drag-split`, `drag-margin-space`, `link-dragged-in`, the picks, `drag-to-favorites`, `drag-favorites-leave`, `landing-folder`, `drop-url-sidebar` | not played | 0.1–1.0 % | |
| `drop-url-page`, `favorites-empty-red`, `favorites-empty` | not played | 0.1 % | |
| `drag-copy` | not played | 1.0 % | |
| `favorites-guide`, `favorites-first` | not played | 1.2 %, 0.2 % (from the fixture, as their steps are meant to play) | GPUI draws the held tab in its window, AppKit's drag image is a window of its own; the guide sits where AppKit's does (the 2 pt came from pressing another row) |
| `drag-page-split` | not played | 1.6 %, dropped 0.3 % | Two rows are named "Violet": the step now presses the top one, as the Favorites' steps the bottom one (`pick`), and plays from the fixture |
| `pip-key-held` to `pip-idle` | not played | 0.0–1.6 % | |
| `export-data`, `plugin-toolbar`, `plugin-tab-menu` | not played | 0.1 %, 1.4 %, menus alike | |
| `share`, `capture-area-outline-open`, `-card`, `-card-closed` | not played | 1.2 %, 0.3–0.7 % | |
| `folder-preview` | not played | 1.5 % | Moved before the account steps: those start the copies again without the imported folder and leave Settings in front |
| `split-closed`, `today-folder`, `-named`, `easel-live-menu`, `auto-archive`, `pinned-peek-click`, `webkit-peek-click` | not played | 0.2–0.4 %, menus alike | |
| `easel-fixture-zoomed` | not played | 2.4 % | Glyph edges |
| `appearance-light`, `mini-player-volume-light` | 20.4 % (front) | 0.2–0.3 % (front, 3 of 3) | Not reproduced; the shell turned light each time |

The page context menu's crash ("Popup menu is out of bounds", seen on 2026-12-11 in a copy on the parity display):
72 right-clicks over DevTools and with the real pointer, in both copies, on the run's display alone, on a run's display
beside another (off the screen's origin, as on a Mac with a display of its own) and on the remaining display after the
run's went away: every one opened its menu (AppKit's 11 items, Chrome's own 15 in the GPUI copy, which laid out no menu
of its own then; below) and none aborted. Chromium positions the menu from `NSApp.currentEvent` whenever that is a mouse event,
of whatever window, so a right-click that comes with none of its own (DevTools, an agent) can still place it off every
screen; it was not reproduced on this build.

**The front and pointer steps after the background run (2026-12-11, 10:58–13:30, fresh build, `--pointer` with the
idle gate, `OPENARC_PARITY_ALLOW_FRONT=1`, `OPENARC_PARITY_FRONT_CURVES=1`).** The scenario in groups of 20 from the
fixture, the groups with a front or pointer step (all but 9, 10, 26, 28, 32), until someone came back to the Mac at
group 22. 97 of the 142 front and pointer steps have a result: 73 within 1 %, 78 within 2 % (median 0.30 %); all 361
pictures of the run: 291 within 1 %, 326 within 2 % (median 0.22 %). The steps the background run had above 2 % only
for playing there: `site-controls` and its reader, dark and lit steps 0.3–1.6 %, `first-window-frame-restored` and
`-centered` 0.0 %, `crash-peek-reloaded` 0.2 %, `library-download-preview` and `-closed` 0.0 % and 0.2 %; played in
the background again since: `devtools-split-open` 0.3 %, `webkit-addon-prompt` 0.1 %, `webapp-extensions` 1.9 %,
`-selected`, `webapp-dark`, `-dark-back`, `webapp-new-boost` 0.0–1.6 %.

Found and fixed: the `peek-tab-back` flake was the browser window losing its engine events. Its event loop updated it
with `update_in`, which finds an entity's window as the last one that drew it; a small window that read the browser
window drew it last, so once the small window closed (`crash-small-window-gone`, its renderer killed) the update
failed and the loop ended for good. The tab then kept its old title and Back and Forward, the crash page stayed after
a reload, and ⌘L and typing changed nothing it showed: the next group's Peek tab still read "Green". The loops of the
browser window, the small window, Peek, web apps and the chat panel now update in the window they started in
(dbfd1ae7); `crash-small-window-reloaded` 79.6 % to 0.2 %, the Peek steps after it 0.3–0.7 % in 3 of 3 runs (but `peek-find-closed` in the background, below). Also: a
crashed page's view that takes the keyboard back as its window becomes key gives it to the window, as the crash page
stands in its place and the window's shortcuts and menu actions found no element to start from. AppKit's ⌘F opening
the window's find bar under the card happens only in the background, where its card is not the key window of an app
in front; played in front, both cards take ⌘F and Escape (`peek-find` 0.4 %, `-find-closed` 0.3 %; 79 % in the background). The card's front steps found no card
after that Escape: `peek-reopened` opens it again (0.7 % in the background).

| Steps | Differs | Why |
| --- | --- | --- |
| `appearance-light`, `mini-player-volume-light` | 20.4 % | Front only: the shell stayed dark after View ▸ Appearance ▸ Light in front (0.2 % played in the background); not followed up |
| `command-bar-search-menu`, `library-space-menu`, `-card-drag`, `split-row-menu`, `easel-*-menu`, `webapp-*` | 12.5–100 % | Each group of 20 started after the step that opened what they act on (the command bar, the Library, the split, the Easel, the web app); played with those steps in the background they are within 2 %, the pointer ones not yet |
| `window-move-*` | 100 % | AppKit's window was left on another display as someone came back to the Mac |
| `command-bar-search-tooltip`, `easel-fixture-all`, `-nudged` | 2.2–2.9 % | As before |

Not played in front yet (someone at the Mac): the window moves and zooms, `drag-split`, `drag-margin-space`,
`drag-copy`, `link-dragged-in`, the picks, the Favorites' drags, `drag-page-split`, Picture in Picture's pointer
steps, `export-data`, `plugin-toolbar`, `plugin-tab-menu`, `share`, `folder-preview`, the area capture's card,
`auto-archive`, `pinned-peek-click`, `webkit-peek-click`, and the groups' boundary steps above (45 steps); they keep
their 2026-12-10 and 2026-12-11 results.

**Settings' toolbar, the plugins and the toolbar palette (2026-12-11, 09:00–11:00, fresh builds, `--pointer` with the
idle gate).** Every system symbol the shell drew on the Mac lost its size and weight: the monochrome configuration
applied to the configured image replaced both, so each symbol drew at the regular weight and the default size,
stretched over its picture; semibold and bold ones were a fifth lighter than AppKit's (the address row's Copy Link and
a plugin's button, the toolbar palette's icons). Now the two configurations are combined. Settings' toolbar draws its
symbols as `NSToolbarImageView` does, at the system font's 20 pt and the medium scale (`symbolFont`, `symbolScale`
read from a live toolbar), not 15 pt at the large scale: rendered at 2 pixels a point, as SF Symbols sets a large
glyph about a point narrower at 3 (a 20 pt gear 21 pt wide, 22 pt at 2), centered 16 pt under the item's top; its
items take whole points, the title's width rounded up and 12 pt, 55 pt at least, 1 pt apart. The address row's
tooltip names the page's whole address, as `BrowserNativeURLButton.tooltipTitle` does (the shell's row had none:
`plugin-toolbar` caught AppKit's bubble only). The toolbar palette's names sit half a point higher. In AppKit: a
plugin view's item rows ran past the panel's trailing edge, cutting off the last button ("Say hello"); a row keeps
the stack's insets on both sides now and its texts give way, as the shell's rows do. In `settings-general` the
toolbar's share of the differing pixels fell from 0.4 % of the window to 0.2 %; the 1.3 % left lies in the pane's
text, glyph edges of lines that sit where AppKit's do, so 1 % is out of reach there for now.

| Step | Before | After | Left |
| --- | --- | --- | --- |
| `settings-general`, `export-data-pane` | 1.8 %, 1.6 % | 1.5 %, 1.4 % | Glyph edges of the panes' text; Accounts to Profiles half a point left |
| `settings-accounts` to `settings-advanced` | 0.8–1.8 % | 0.4–1.4 % | The same |
| `export-data`, `-sheet` | 0.1 %, 0.1 % | 0.1 %, 0.1–3.0 % | The system's save sheet a point apart in one run |
| `plugin-toolbar` (pointer, first played) | 2.7 % | 1.6 % | |
| `plugin-tab-menu` (pointer, first played) | — | menus alike | |
| `plugin-view` | 2.8 % | 2.7 % | Glyph edges; "Say hello" half a point wider, so both buttons sit half a point left |
| `plugin-consent` to `plugin-off`, the rest | 0.0–1.0 % | 0.0–1.0 % | |
| `toolbar-customize` and the palette's steps | 1.7 % | 1.3 % | Blue's favicon |
| `window` to `command-bar-closed` (regression check) | 0.0–1.4 % | 0.0–1.4 % | `favorite-hover` 1.2 % to 0.5 %, `reload-tooltip` 1.4 % to 0.9 % |

**The gaps left by the steps above 2 % (2026-12-11, 04:00–05:00, fresh builds, `--pointer` with the idle gate).**
Closed in the shell: an Easel's or a note's tab sent to a page by its address now goes Back to the Easel, as AppKit's
tab, which holds the engine's empty page under the canvas: the tab loads that page at its own address first and goes on
to the address asked for once it has loaded; the editor takes the page's place while the tab is at its address, and the
tab keeps its own title (`easel-page-back`, a new step, 25.1 % to 1.3 %). It needed the app's `openarc://` pages in the
shell's Chrome engine on the Mac, which had none (an Easel's address ended on `about:blank`): `openarc-chrome` now
hands the engine the pages `BrowserChromeEngineMain` serves, by host from the Rust core. The command bar completes typed
text inline as AppKit's `inlineCompletionSuffix` does, the added part selected; Delete takes the completion off and
puts the search first (`removeInlineCompletion`), and typing selects the top row again (`command-bar-completed` 1.2 %,
`-completion-removed` 0.9 %, new steps). GPUI counted the space after a wrapped line's last word toward the width, so a
line that just fits wrapped a word early, where Core Text lets the space hang (GPUI patch 0034; the Interface row's
detail in `settings-general`). Settings' toolbar titles sit a point higher. The onboarding's selected tile strokes its
edge half outside, moving nothing in it (its picture and title sat 2 pt down), and its checkboxes are 16 pt, gray
without an outline when off in a background window. A disabled `NSButton` draws its tinted symbol at half its opacity
again: Back and Forward without history were twice as bright as AppKit's, in the sidebar and the toolbar; while the
toolbar is customized each item keeps that look. The toolbar palette's names keep a label's inset and line padding
(80 pt, "Open Extensi…") and its hint sits 2 pt in at its frame's top. In AppKit: Settings' badges drew a filled
symbol's inner mark white over its shape (a plain disc for Automatic Updates, a plain triangle, a plain shield); they
draw in one piece now, as a template does.

| Step | Before | After | Left |
| --- | --- | --- | --- |
| `easel-page-back` (new) | 25.1 % | 1.3 % | |
| `command-bar-completed`, `-completion-removed` (new) | — | 1.2 %, 0.9 % | A row's favicon (Blue's loaded only in GPUI) |
| `export-data`, `-sheet`, `-pane` | 4.6 %, 3.0 %, 1.8 % | 0.1 %, 0.1 %, 1.6 % | Settings' toolbar symbols (closed, above) |
| `settings-general` | 2.1 % | 1.8 % | The same symbols (closed, above) |
| `toolbar-customize` and the palette's steps | 2.1 % | 1.7 % | Blue's favicon; the names half a point low (closed, above) |
| `onboarding-look`, `-import` | 2.2 %, 2.0 % | 0.8 %, 1.3 % | |
| `easel-fixture`, `-all`, `-nudged`, `-cleared`, `-zoomed` | not played | 1.3 %, 2.1 %, 2.1 %, 1.3 %, 2.2 % | Selection outlines and glyph edges |
| `plugin-consent` to `plugin-off` | not played | 0.0–1.0 %, `plugin-view` 2.8 % | `plugin-view`: glyph edges, its buttons half a point left; `plugin-toolbar` and `plugin-tab-menu` (pointer) skipped, someone used the Mac (played above) |
| `blocked-page-open`, `blocked-page` | not played | 1.3 %, 0.2 % | |
| `max-tidy-wave`, `max-tidy-done` | not played | 2.0 %, 2.3 % | The model grouped the tabs differently in each copy |

**The steps above 2 %, played again (2026-12-11, 02:00–04:00, fresh builds).** With nobody at the Mac, `--pointer`
and the idle gate, each in a group from the fixture with the steps it builds on. Found and fixed in the shell: Up,
Down and ⌘↑/⌘↓ put the chosen row's address or search in the command bar's field, as AppKit's
`previewDisplayText` does (`command-bar-previous-group` showed the typed "gr" where AppKit shows the row's address);
⌘B in an Easel's text and in a note opened the chat instead of setting bold (a binding of no context ranks with the
deepest context's, the later one first, and the menus' were bound after the editors'; `easel-bold` to
`-struck` 2.1 % to 0.6 %, and every step after them, which kept the chat open); GPUI's `MouseExited` left the
window's pointer position inside, so the Library button's tooltip and tray stayed after the pointer left (GPUI
patch 0033); labels keep a text cell's 2 pt inset in the downloads tray, the site controls, the folder preview and
the toolbar palette, and AppKit's surfaces fill and stroke their frame half a point in (the site controls' keys,
badges and chip; the folder preview's border took room and pushed its rows down a point); a tooltip's key cap
drew its face only over the cap's padded middle; an emoji sat 0.3 pt low; the create menu's keys a point low;
byte counts kept a fraction's trailing zero ("11.0 MB", "2.0 MB"). In AppKit: View ▸ Add Add-on to WebKit Pages from
the background ran its prompt app-modal, which only asked for attention (`webkit-addon-prompt`); it is a sheet on
the browser window now. In the harness: hovers and trays are captured with the copy's windows only
(`parity/shot.swift`), not the other apps around them; the pointer rests right of both windows after a hover;
About, the Task Manager and Settings are captured inactive in front runs too; a pop-up's menu fading out no longer
passes for the sheet it opened (`settings-engine-relaunch` could not be captured); a composite step settles on its
composite (`devtools-split-open` caught AppKit's tools window mid-dock); Accounts is shown again before the shared
links are read.

| Step | Before | After | Left |
| --- | --- | --- | --- |
| `icon-picker` | 6.7 % | 1.2 % | |
| `site-controls`, `-reader-open`, `-dark-open`, `-lit` | 4.9–5.0 % | 1.6 % | |
| `webapp-extensions`, `-selected` | 5.6 %, 1.6 % | 1.9 %, 1.3 % | |
| `command-bar-search-tooltip` | 5.0 % | 2.9 % | AppKit strokes the panel's border on its edge, GPUI inside it; the field's globe |
| `library-tooltip`, `tray-tooltip` | 4.0 %, 4.1 % | 0.9 %, 2.0 % | The downloads' ages ("35 seconds ago" against "19 seconds ago") |
| `pinned-close-hover` | 3.7 % | 0.7 % | |
| `task-manager`, `about` | 3.7 %, 2.5 % | 2.5 %, 2.4 % | Each copy's own processes and name |
| `folder-preview`, `share` | 3.3 %, 3.0 % | 1.9 %, 1.4 % | |
| `create-menu`, `toolbar-customize` and the palette's steps | 2.1 %, 2.3 % | 1.5 %, 2.1 % | |
| `webapp-new-boost` | 100 % | 1.2 % | Its group had started without the web app open |
| `settings-engine-relaunch` | 100 % | 0.1 % | |
| `crash-peek-reloaded`, `devtools-split-open` | 70 %, 26.6 % | 0.2 %, 0.4 % | |
| `webkit-addon-prompt` | 9.8 % | 0.1 % | |
| `export-data` | 93 % | 4.6 % | Both save sheets alike, GPUI's a point higher on Settings, whose toolbar items sit a point lower than AppKit's (closed, above) |
| `settings-general` | 2.1 % | 2.1 % | The Interface row's detail wraps a word earlier (closed, above) |

Not played again in this run: `plugin-toolbar`, `plugin-view`, `easel-fixture-*`, `onboarding-look`, `max-tidy-done`,
`blocked-page-open`; played in the run above.

**The background run (2026-12-10, Debug build, `./build.sh build` and `parity.py prepare` fresh).** The whole
scenario again after the night's changes, 606 steps in 31 groups of 20 in its order, each from the fixture, in the
background only (no `--pointer`, no front: someone used the Mac): 465 steps played, 141 skipped as front or pointer
steps (the hover, tooltip and menu-by-pointer steps, drags, resizes, the curves taken with a copy in front). The
pasteboard's count moved under the run several times while someone worked at the Mac, which stops a group; those
groups were played again until each of their steps had a result. Per step the latest result counts. Of the 443
pictures, 339 differ by 1 % or less and 413 by 2 % or less (median 0.25 %); 18 steps are judged by frames, menus or
switch states. Nothing the 2026-12-09 run had within 2 % came back worse for a reason of the shell's own, except:

| Steps | Differs | Why |
| --- | --- | --- |
| `peek-tab-back`, `-zoomed`, `-zoom-reset`, `-find`, `-find-closed` | 80–81 % | Fixed: the window's event loop ended once a small window closed (dbfd1ae7, above). In one of three runs the tab under the Peek card took the card page's title ("/ Green") and its Forward button, as if the shift-click's navigation reached the tab; the next step finds no "Peek" row. Not reproduced in two runs since; the other runs match within 1.3 %. In another run AppKit's ⌘F in the card opened its window's find bar and Escape closed the card (`peek-find-closed` 79 %) |
| Peek badge | — | Showed an icon of the card's site (any of its pages) where AppKit shows the card page's own icon or the globe; fixed (26c5fc36) |

The rest above 2 % comes from playing in the background: `site-controls`, `-reader-open`,
`-dark-open`, `-lit`, `-reader` 3.3–41.8 % and `webapp-extensions`, `-selected`, `webapp-dark`, `-dark-back`
4.9–66.1 % (`NSPopover`'s glass in its inactive look, as the AppKit copy is never the active app, where the shell's
popovers keep the active one; the parity copies now show `NSPopover`'s active look too, see below); `webapp-new-boost` (the editor opens in neither copy
without activation), `settings-engine-relaunch` (the relaunched copies' windows cannot be captured),
`first-window-frame-restored` and `-centered` (each copy reopens at its own kept frame, which earlier skipped steps
left apart; the launch's activation is stopped), `webkit-addon-prompt` 9.8 % (the prompt asks for attention);
`crash-peek-reloaded` 70 % and `library-download-preview-closed` 66 % in single runs (AppKit's window captured at
another size; both show the same page, and the other runs are within 0.2 %); `library-download-preview` 49 % in one
run (QuickLook's own panel size per copy, as noted below); `devtools-split-open` 26.6 % (AppKit's tools window caught
mid-draw; 0.4 % in the run before). Within 3 %: `task-manager`, `about`, `plugin-view`, `max-preview`,
`-preview-loading`, `max-tidy-done`, `toolbar-customize`, `-reset`, `onboarding-look`, `settings-general`,
`create-menu`, `easel-word-selected`, `easel-font-mono`, as before (each copy's own processes and name, glyph edges).
The front and pointer steps keep their results from the 2026-12-09 run below, except those played again below.

**The front and pointer steps, played again (2026-12-10, 17:30–18:10, fresh build).** With nobody at the Mac and
`--pointer --mac-free`, the groups most likely touched by the night came first, each from the fixture: the sidebar's
menus and renames, the drags and picks, the Favorites' drags, moving tabs to another window, Peek, Split View, the side
panel, the first small window, the Library (from `folder-into-space`) and the picks (from the fixture). 57 of the 141 steps
the background run skipped have a result again: 47 within 1 %, 54 within 2 %. Over the whole scenario, 486 pictures
compare: 377 within 1 %, 459 within 2 % (median 0.28 %); 84 steps keep the 2026-12-09 results (the window moves, the
toolbar's and bookmark's drags, the Easel's menus and marks, picture in picture, the swipes, the other small window's steps, hovers and
tooltips of groups not reached). Found and fixed: a tab held at the sidebar's edge switched Spaces, but the page under the drag
selected it again in the Space it left, so the window went back with its sidebar stopped halfway (`drag-margin-space`
99 % to 0.2 %, and `drag-copy`, `link-page`, `link-dragged-in` after it from 99.6 % and 20.5 % to 0.1 %). Also
found: `site-controls`, `-reader-open`, `-dark-open` 38.7–41.8 % over the fixture's green page, also in front (13.4 %
at most on 2026-12-09). The shell's popover glass keeps its active look whatever has the keys (cba1800d, as asked);
`NSPopover`'s window follows the window it points from, which in a parity copy never has them, so AppKit's glass
showed its inactive look, lighter and more blurred. In lldb, the shell's popover window made to follow its parent
again matched AppKit's (38.7 % to 5.2 %). A parity copy (`--parity-background`, `BrowserMain.mm`) now has
`_NSPopoverWindow` answer `_hasActiveAppearance` with yes, as over a key window in a person's use: `site-controls`
and the rest 4.9–5.0 % over the green page and the article, `webapp-extensions` 66.1 % to 5.6 %, `-selected`,
`webapp-dark`, `-dark-back` 1.6 %. `export-data`'s AppKit save panel was not found (GPUI's
opens and is cancelled). `pinned-close-hover` 3.7 % (GPUI's row tooltip already shows at the capture),
`icon-picker` 6.7 % (as before). `peek-front-*` and `peek-card-*` found no card in either copy after the card closed
in the step before: unchecked.

**The rest of the front and pointer steps (2026-12-10 23:00 to 2026-12-11 01:10, fresh build).** With nobody at the
Mac, `--pointer` and the idle gate (no `--mac-free`), the 84 steps left: the groups in order, then the steps that need
their state played from it: the window moves and the bars' drags from `site-toolbar`, the Easel's marks from
`new-easel` and its menus and pinch from `easel-fixture`, picture in picture from its page, Peek in front from
`peek-open`, the folder preview from the welcome's import. Now no step of the scenario is unchecked since the night's
changes: 559 pictures compare, 438 within 1 %, 523 within 2 % (median 0.30 %); 53 steps are judged by frames, menus
or switch states. The new ones all within 2 % but the tooltip and hover steps as before (`command-bar-search-tooltip`
5.0 %, `library-tooltip` 4.0 %, `tray-tooltip` 4.1 %, `share` 3.0 %, `folder-preview` 3.3 %, `task-manager` 3.7 %).
Fixed in the harness: the click step dropped its `at`, so `pinned-peek-click` clicked the first element it found and
closed both windows (now 0.3 %, the card in both); Export Data scrolls on until its button is in the window, which
AppKit's pane needed: AppKit's save sheet opens on `OpenArc-session.json` and is cancelled. It differs from GPUI's
(`export-data` 93 %): the shell's save panel is a window of its own (`prompt_for_new_path`), AppKit's a sheet on the
Settings window. Peek from a pinned WebKit tab beside the Chrome engine (`webkit-peek-*`, run by name,
`siteEngines` set for the fixture's site): GPUI opened the card where AppKit's WebKit tab left for the other site;
AppKit's WebKit pages now ask too (b778bbfa), 0.4–0.5 % with the real pointer. Still above 2 %:
`webapp-new-boost` (the editor opens in neither copy in the run), `settings-engine-relaunch` (the relaunched windows
cannot be captured), `devtools-split-open` 26.6 % and `crash-peek-reloaded` 70 % in single background runs (AppKit
caught mid-draw or at another size).

**The final run (2026-12-09, Debug build, `./build.sh build` and `parity.py prepare` fresh).** Every step of the
scenario, 540, with the front and the real pointer allowed while nobody used the Mac
(`OPENARC_PARITY_ALLOW_FRONT=1 OPENARC_PARITY_FRONT_CURVES=1 --pointer --mac-free`), in 28 groups of 20 in the
scenario's order, each from the fixture again; none skipped. Steps whose group left them without the state they
build on were played again in groups that give it, as on 2026-12-08: the Library from `folder-into-space`, the
Boosts and the downloads from `boost-space`, the window steps from `incognito-closed`, the installed site from its
window, the bars from `site-toolbar`, the drag extras from `window-zoom-header`, the picked tabs and the Favorites'
drags each from the fixture, `window-zoom-fill` alone, the video window from its page, the plugins through Settings,
the welcome's import to the folder preview, and Max from its setup. Per step the latest result counts.

48 steps compare no picture and all match on their own terms (menus item for item, as on 2026-12-08: `app-menus`'s
Enter Full Screen key and `window-menu-order`'s Pin Tab title; where windows land; switch states). The pointer steps
the owner's return left out were played afterwards with the idle gate (the copies' input idle 150 s before each group,
no `--mac-free`): the welcome's import to the folder preview, the Favorites' drags (all 1.7 % or less), `sync` with
`accounts-signed-in` (0.1 %), `share`, the picked tabs and the hover and tooltip groups. Of the 492 pictures, 393
differ by 1 % or less and 466 by 2 % or less (median 0.3 %). Above 2 %:

| Steps | Differs | Why |
| --- | --- | --- |
| `webapp-extensions`, `-selected`, `site-controls`, `-reader-open`, `-dark-open`, `-lit` | 2.3–13.4 % | `NSPopover`'s glass behind the card at the same place in both; the glass bends the window's edge behind it differently |
| `icon-picker` | 15.5 % | Taken from the screen with each copy in front: the same grid, field and categories over different backdrops in the glass |
| `task-manager`, `about`, `create-menu` | 2.8 %, 2.5 %, 2.1 % | The Task Manager's rows are each copy's own processes; About's name line is each copy's own name; the create menu's capture takes in the window under its corners |
| `library-tooltip`, `tray-tooltip` | 4.2 %, 4.1 % | The screen around the window in a hover's capture, and the downloads' ages |
| `share` | 3.0 % | As on 2026-12-08 (3.1 %): the GPUI copy, reading the list after both shared, also lists the AppKit copy's folder, and the tab the run opens at `openarc://share/<id>` through `openarc open` stays "share" in AppKit and turns blank in GPUI (`opened_page_address`, as a page's own link is handed over) |
| `folder-preview` | 2.9 % | The screen around it and the ages; its rows show their site's icon in both (which of the site's two equal icons is each profile's own pick in the core's query), and Papers keeps its hover under the open preview in both |
| `plugin-toolbar`, `plugin-view`, `plugin-theme`, `toolbar-*`, `easel-fixture-*`, `onboarding-look`, `small-window-find-typed`, `max-tidy-wave` | 2.0–3.1 % | Glyph edges |

Curves, each copy in front in turn, from each one's own first moving frame (AppKit against GPUI); 31 steps record
one: 21 within a frame (17 ms), 10 outside:

| Step | AppKit / GPUI | Why |
| --- | --- | --- |
| `folder-collapse` | 166 / 201 ms | As on 2026-12-08: GPUI's icon of 96 drawn steps still moves a dot by a pixel after AppKit's last change |
| `pinned-collapse`, `previous-space`, `address-slide-in` | 97 / 120, 149 / 168, 117 / 134 ms | A frame or so apart; within a frame on 2026-12-08 (`pinned-collapse`, `previous-space`) and as wide in AppKit's own runs |
| `close-tab`, `library-downloads` | 67 / 0, 51 / 0 ms | Played again on 2026-12-08 with the same reason: the next tab's live page draws again; the curve's threshold sees only AppKit's first frames |
| `library-spaces` | 349 / 183 ms | As on 2026-12-08: both widen on the 0.2 s spring; AppKit's page takes its final size when its spring settles |
| `landing-folder` | 149 / 116 ms | As on 2026-12-08: both rows settle at the same frame from the release; AppKit's folder row keeps a hover fill until its landing ends |
| `site-controls-open-motion` | 333 / 233 ms | The card pops in at the same frames in both; AppKit's curve ends with a second change of the window behind it, 350–550 ms after the input, which only shows with the copy in front (in the background run of 2026-12-08: 133 / 217 ms, the other way round): the window's look as its popover takes the active look, not the popover's motion |
| `chat-hide` | 49 / 18 ms | Frame by frame both move the window in two or three frames (AppKit 18, 10, 3 % of the window, GPUI 17, 12 %); over three runs AppKit took 33, 33 and 49 ms and GPUI 17, 33 and 18 ms, so the threshold's end falls a frame apart, as in the run before it on the same build (33 / 33 ms) |

Linux: `script/gpui_shell/linux_check.py` passes all 30 of its steps (above).

**Fixed in the 2026-12-09 round.** GPUI drew a window covered by another app's no frames, so the accessibility tree
AccessKit asks for on a client's first read waited for the window to show: the Boost editor and an installed site's
site controls listed nothing while the AppKit copy covered them (`boost-invert` to `download-document` 2.7–72 %,
`webapp-dark`, `-capture`, `-new-boost` 81–91 %; now 2.6 % at most). GPUI patch 0025 draws the tree for a window not
visible at once; the parity copies, which keep drawing their covered browser window, now draw its pop-ups too, which
showed their look from before the last press. Any window of the shell closing gives the keys to the browser window
highest on screen, made key without coming forward while the app is behind, as AppKit makes the next window key: ⌘R
after a small window over a crashed page closed reached no window (`crash-small-window-reloaded` 79.5 %, then
`devtools-right` 57.6 % and `-closed` 79.5 %; now 0.1 %). A folder with an icon of its own draws it on the folder's
front panel in the line color, where AppKit draws it, instead of the symbol alone. A missed site icon is read again
once the engine may have recorded it, and the rows drawn again then. In the AppKit interface (main has it too), the
theme picker kept a plugin's theme after the plugin was turned off; it shows OpenArc's look, as the window does. The
imported Space's unloaded tabs and the folder preview's rows (Long read, Orange) showed the plain square where AppKit
shows their site's recorded icon: traced in a background copy, the core found the site's icon for them, but the same
pages, loaded in the fixture's Space, had named the `favicon.ico` the engine proposes, which does not exist, and the
shell kept "named an icon" and "loaded without one" per address, so every row of that address took the loaded tab's
answer. Both now hold per tab and address, kept after the tab's page is gone, as AppKit keeps `faviconURLString` per tab; `import-sidebar`
shows Long read's site icon in both (which of the site's two icons each profile picks is the core's, the same query
on each profile). The harness: a drag or window move presses once its copy is active and topmost at the press (a press on the inactive
AppKit window only brought it forward: `library-card-drag` 33 %, `window-move-margin`); Settings and About are
captured with both copies behind (`settings-engine-relaunch` 10.9 % to 0.1 %); a step judged by window frames,
switch states or the video window reports whether they match; a Max step whose agent call gets no answer in 60 s goes
on (`openarc open …/max/download.html` timed out in both copies and stopped the step's thread). A row that comes
in under a resting pointer (the folder Add to OpenArc puts at the top, a sheet closing over the list) took the hover
on the next frame and opened its preview (`share` 5.0 %); a row now takes the hover only from a move in its own
dispatch, not from the first move after the window's activation changed nor from a press, and rows rest until the
pointer moves, as AppKit's tracking areas report only movement (a scroll under a still pointer still hovers, as
`syncHoverWithPointer` does). A row whose preview is open keeps its hover while the preview has the keys, as
AppKit's Papers does. ⌘W with picked tabs that `pick-drag` had pinned only unloads them in both (AppKit's
`archiveTab` resets a pinned tab, as the shell's does); AppKit keeps the pick and GPUI dropped it, and now keeps
what is still listed (`pick-archive` 1.5–2.0 % to 0.2 %). Also in the harness: `prepare`'s seed
copy posts a Return, which the HID counts as input, so a run started within the gate's minute skipped every pointer
step as if the owner were at the Mac: the run now knows that input as its own and waits the minute out.

**Fixed after the final run (2026-12-08).** Apple Intelligence reaches the shell on the Mac (**Apple Intelligence**
under Page tools): `notify-me` and `describe-boost` 0.0 % (12 %, 4.6 % before), and a Boost written from a
description in both copies 0.2 %. Text set differently: About, the Task Manager and the welcome opened at a
fractional origin, which put their content half a point off; About's title bar takes the title bar's color and its
credits start where AppKit's paragraph puts them; the Task Manager's table takes AppKit's background, 11 pt regular
header titles in the header's color with the dividers between them, its cells truncate where the table's spacing
ends them and its text sits as its labels set it; the create menu's keys end at the row's end less their own width
and its symbols and titles sit half a point lower; a shortcut's title keeps a label's 2 pt inset, and the shortcuts'
search field its own placeholder color and insets; a label's height follows AppKit's at every size (15, 18, 23–26 pt
were a point off). `settings-shortcuts` 1.7 %, `settings-max` 1.4 %, `onboarding-look` 2.2 %. The link status pill
(`link-status`, `link-status-gone`, two steps more), a loaded page's icon (only the one it names, no longer its
site's: the teal dot on the Max fixture's pages) and Back after Instant Links; the Max steps play in both copies at
once, every one at 2.0 % or less (see Max).

**Fixed in the final round.** A tab let go on a closed folder: GPUI showed the hover of the row under the pointer
right after the drop, and the folder preview it opens, which as a window of its own took the browser window's key
status and hid Clear; AppKit's rows track nothing during and right after a dragging session, so GPUI keeps the hover
a drag started with and shows none after the drop until the pointer moves (`landing-folder` 417 / 569 ms before, its
end set by a live page beside the sidebar, which landings now leave out of their curve, `motion_crop`). GPUI's closed
folder with the tab on screen under it lacked the three dots on its icon, and its icon did not open while a tab over
the row would go in. GPUI's first window opened on the first Space at launch and when File ▸ New Window reopened it
over a lone incognito window, where AppKit opens it on the Space it was left on (`browser.session.selectedSpaceIndex`;
`lone-incognito-new-window` 99.8 % before, 0.1 %). `linux_check.py` and `gpui_shell.sh linux-run` started no X display
once the build host had restarted: their check for a running Xvfb matched the remote shell running it.

Still open: the popover glass; the AppKit copy becoming active for a moment on a step's click (`new-window-tab`;
undone at once, logged as `parity-background: activated`).

Fixed since: in front groups, a tab carried to the window behind after the small window's front steps landed under
the AppKit copy's window, as the first `ax raiseall` after GPUI's activation left GPUI's first window there, so GPUI
opened a Blank Window (`tab-move-to-window` 82 %). A real-pointer drag now raises the copy's windows until its window
at the drop point is the topmost one there (`ax topat`, up to four times; it took a second raise for one copy in each
run), and `ax raiseall` raises them in the window server's stacking order, not AX's list; F09 as a group 0.1 %, its
first window 0.2 % (2026-12-08). The group leaves its small window open, so its `tab-move-out` finds no Violet row in
the newest window in either copy; the whole scenario moves the small window into a Space first.

The pointer tier through per-process events: most of it cannot go that way. A background window gets no hover (AppKit
tracks rows only in the key window); cua-driver refuses modified clicks in the background and cannot finish a macOS
drag-and-drop session there, which the sidebar's drags are; a context menu takes the keyboard while it is open; window
moves, swipes and pinches go through the window server. Only plain clicks go per process (cua-driver's background
click, allowed on the run's display).

Done so far: the palette (generated from `BrowserChromeColors`), SF Symbols drawn by AppKit, the window controls, chrome
buttons with their hover and press motion, the header, rows, divider, New Tab and footer dock, the page's insets and
shadow, the pinned sidebar's slide, Space themes (gradient and texture drawn by the core for both interfaces) with their
cross-fade, the sliding Space pager, restored tabs loading at launch as AppKit loads them, site icons (the profile's
recorded ones through `CoreHistoryStore`, a page's new one fetched from its address), and the command bar: its panel,
shadow, field, rows, the latest tabs before anything is typed, the page and the latest tabs for ⌘L, and the
core-ordered list after. Also the Space icons in the dock and header, the folder icon swinging open (its perspective
projected into an SVG, since GPUI has no 3D transforms), rows moving as tabs come and go, find in page on the Chrome
engine with the find bar, the page loading bar frame for frame (the fixture's `slow.html` answers after 4 s), and
the tab rows' context menu (the `tab-menu` and `pinned-tab-menu` steps), and hover only in the key window: AppKit's
rows and buttons track the pointer there alone (`activeInKeyWindow`), so a window in the background shows no hover
in either.

Learned on the way, for the loop and for GPUI:

- `localhost` and `127.0.0.1` pages are in Developer Mode (a host under each row, the developer toolbar), so the fixture
  serves `openarc-parity.localhost`.
- GPUI caps an inactive window at 30 frames a second (`inactive_frame_interval`); the browser window turns that off,
  as AppKit's windows animate at the display's rate in the background too.
- A covered window's `CADisplayLink` pauses. A copy started with `--no-activate` paces GPUI with the display's
  `CVDisplayLink` instead (`GPUI_MACOS_DISPLAY_LINK=cv`, `ThirdParty/gpui/patches/0008`), so background recordings
  show every frame.
- Moving a page view by its frame costs Chromium main-thread work on every frame. `NativeView::set_offset`
  (`patches/0009`) moves it through its layer while its frame stays put, presenting GPUI's scene in the same
  transaction, so the page and its opening in GPUI's drawing move together.
- AppKit's layer shadows lie upward: a layer of an unflipped view takes a positive offset up, and its radius is the
  Gaussian's sigma, which GPUI's `blur_radius` is too. A border GPUI lays out takes room; AppKit strokes it over.
- Translucent fills come out darker in GPUI on a display whose tone curve is not sRGB's: the AppKit window
  composites each layer in the display's colors, GPUI composites in its own buffer (sRGB numbers, tagged Display P3)
  and the result is converted after. On the external monitor of the check (a curve near gamma 1.96) the selected
  row's white at 0.2 shows 51 in AppKit and 45 in GPUI, the dim Space title's 0.45 shows 115 and 104; opaque colors
  agree. On a display with sRGB's curve, such as the Mac's own, both agree. Matching it everywhere means rendering
  GPUI in the display's color space, a change to its renderer.
- Motion clocks start on the first frame that reads them (`Animated`), as `BrowserNativeAnimation`'s timer does, and
  curves are compared from each one's own start: delivering a background key through a menu takes AppKit about 20 ms
  and GPUI about 80 ms, which is the input path of the check, not of a person's keystroke.

## Inventory

These notes record the migration by surface. The dated comparisons and references to both interfaces describe
earlier builds. The Mac now runs only GPUI. See [the remaining differences](gpui-shell.md#not-done-yet) and
[the animation timings](animations.md).

### Window

- Window background material and Space color tint (`BrowserChromeBackgroundNSView`, `BrowserSpaceColor`), the
  0.19 s theme cross-fade between Spaces (spec). GPUI: the Space's theme as the core draws it (`space_theme::gradient`
  and its texture tiles, `render_theme_background`) behind the sidebar and the page, and on a Space change the new
  theme fading in over the old one on that curve, 0.02 s after the pages start to slide (`theme_fade`,
  `Curve::SPACE_THEME`, `fade_theme_from`): `window` 0.1 %, `next-space` and `previous-space` 0.1 %, `theme-editor`
  0.4 %, `theme-swatch` 0.3 % (2026-12-08). Settings' blurred chrome background
  (`browser.settings.blurredChromeBackgroundEnabled`, on by default; off in an incognito window): on the Mac the
  window turns transparent over a material view of its own behind GPUI's (`platform::set_window_blur`,
  `oa_native_window_backdrop`), the HUD window's material in the dark and the sidebar's in the light, behind the
  window and active, as `BrowserChromeBackgroundNSView` takes them; the switch applies at once. GPUI's own blurred
  background takes the material's tint and extra saturation away and showed lighter (`window-blurred` 20.2 %).
  Windows 11 shows the system's Mica backdrop in its place (`MicaBackdrop`, tinted light or dark with the window).
  On Linux the window turns transparent and asks the compositor to blur behind it (KWin's
  `_KDE_NET_WM_BLUR_BEHIND_REGION`, `openarc_native::set_blur_behind`) where a compositing manager announces that
  atom on the root window, the window's solid color at 75 % over the blur as its tint. GNOME's Mutter blurs nothing
  behind a window and offers no request for it (no X property, no Wayland protocol); the Blur my Shell extension's
  application blur is the desktop's only facility there, and the shell uses it as the extension takes it
  (`openarc_native::blur_behind`, asked once over GNOME Shell's `GetExtensionInfo` and `gsettings` with the
  extension's own schemas): releases up to 59 (GNOME 40 to 46) blur a window that asks with `_MUTTER_HINTS`
  `blur-provider=default`, which the shell sets only while the extension's application Opacity is the full 255,
  since the extension lays every window it blurs at that opacity, pages included (230 by default); any release blurs
  a window whose class (`openarc`) its whitelist names, or every window with Blur all, where the person chose that
  look. Elsewhere, and without a compositor, the background stays solid (`platform::window_blur`). Checked on Xvfb
  with KWin 5.24 compositing on llvmpipe and its blur effect loaded: the window carries the property and the
  sidebar shows what lies behind blurred under the tint; without KWin it stays solid (2026-12-10). Checked again
  under KWin and under GNOME Shell 42 (Mutter, X11, on Xvfb) with Blur my Shell 47 (2026-12-11): at its defaults the
  window stays solid; at Opacity 255 the window asks with the hint and the sidebar shows the wallpaper blurred while
  the page stays opaque; with `openarc` in the whitelist the extension blurs it at its own opacity. While a modal
  dialog is attached the extension drops the blur and the transparent window shows the wallpaper sharp. The run starts both copies again
  with it on, then off
  (`relaunch_defaults`): `window-blurred` 0.1 %, `window-solid` 0.1 % (2026-12-08). The other steps run with it off.
  Over the blur the page's corners show the blurred background around them: on the Mac the page's view rounds its
  own corners where they are its frame's (not beside docked tools) and GPUI's hole for it spares them
  (`NativeView::set_corner_radii`, GPUI patch `0027-native-view-corners`), and so do the extension side panel's
  page, a note, the crash page and a moved page's picture, which round their own fills. The sidebar floating over
  the page takes the window's material in a view of its own between the page and GPUI's drawing
  (`openarc_native::MaterialView`, its corners rounded the same way), as AppKit's floating sidebar does
  (`window-blurred-floating` 0.2 %, `window-blurred` 0.2 %, `window-blurred-pinned` 0.2 %, 2026-12-10). A note's
  page and the crash page had square corners before in both backgrounds (`note-typed` 0.3 %, `sad-tab` 0.3 %). An Easel's fill takes the frame's corners too, and an object
  that reaches a corner is cut to it over the blur: what GPUI drew outside that rounded corner is erased
  (`Window::erase_outside_corners`, GPUI patch `0029-erase-outside-corners`) and the Space's theme alone, its own
  opacity, laid there (`space_theme::tint_at`); `easel-blurred` 1.4 %, `easel-blurred-solid` 1.5 %, the corners as
  AppKit's (the rest is the fixture's text, as in `easel-fixture`). The light dots a window capture shows on the
  window's rounded corners in GPUI are pixels at 1 to 4 of 255 opacity from the titled window's own edge (AppKit's
  borderless window leaves them clear); the comparison drops opacity, so they show white there, where a screen
  shows at most 4/255 of them. Rounding
  the window's content to AppKit's 16 pt continuous corner left them and matched AppKit's outline worse, so the
  shell keeps the system's.
- The page's rounded frame and shadow, `BrowserPageBackdrop`; the inactive window's look. GPUI: the window
  is a titled one with a transparent title bar, whose own view drew a 1 px light top edge and a shade under it; it
  is hidden now (`openarc-native`'s `hide_window_buttons`), so the window shows as the borderless AppKit one does
  while it keeps its resizing. The window keeps its title bar strip's presses (GPUI's `app_owns_titlebar_drag`) and
  moves itself from the places the AppKit window's views call `performDrag(with:)` (`window/window_drag.rs`: a layer
  behind their children that starts the system's window move on a press that lands on nothing else,
  `Hitbox::is_frontmost_at` in `patches/0018`): the sidebar's header and the window's margins, where a double click
  zooms or minimizes as System Settings asks (`dragOrActOnBarClick`), and the sidebar's empty places, its Favorites,
  its dock, the hidden sidebar's edge, the toolbar and the bookmarks bar, where it does not. The page's top 36 pt
  move it too while nothing lies above the page (`BrowserPageTopWindowDrag`, the Advanced setting): a local event
  monitor holds a press on the page there until the pointer has moved 3 pt, then moves the window from the press, or
  hands the page the click. Pointer steps `window-move-header`, `-margin`, `-top-margin`, `-sidebar`, `-dock`,
  `-page-top`, `-toolbar`, `-bookmarks-bar` move both windows to the same frame, `-page` and `-page-top-bars` (bars
  above the page) neither, and `window-zoom-header`, `-margin` zoom both while `-sidebar` zooms neither: a double
  click on a Space's empty list opens a new tab (the command bar) in both, the first press still moving the window
  (AppKit's `BrowserNativeSidebarBackground` takes the second press; the shell's layer leaves it to the list,
  `BarPress::DragNotDoubleClick`, so on Windows and Linux too). The shell
  reads System Settings' choice as the app's defaults read it and zooms for everything but Minimize and Do Nothing,
  Fill included, as the AppKit window does (GPUI's own handler filled the screen; unit test of the mapping;
  `window-zoom-fill`, pointer, sets Fill in each copy's own domain, never the person's: both zoom to the same
  frame). A Space
  theme's gradient no longer darkens the window's
  edges (the scaled image carries a copied border past them), and the page's corners take the theme's color there
  instead of black (`window`, `next-space`, `previous-space` 0.1 %).
- Traffic lights placed in the sidebar header (`BrowserWindowControlsView`); with the sidebar hidden, the controls
  and the page's top drag area (`BrowserPageTopWindowDrag`). GPUI: the window's own close, minimize and full screen
  discs in the sidebar's header (`ui/window_controls.rs`, placed by `window/header.rs`; the system's buttons hidden).
  With the sidebar hidden they show only in the floating sidebar, as AppKit's show only where its sidebar is, and the
  page's top 36 pt move the window (`window_drag::set_page_top`, the row above; pointer step `window-move-page-top`):
  `sidebar-hide` 0.0 %, `sidebar-show` 0.1 % (2026-12-08).
- Pinned sidebar show and hide, 0.08 s (spec); the hover sidebar (reveal delay 0.07 s, spring 0.17 s / 0.8) with
  pointer dismissal; sidebar on the right (View → Move Sidebar). GPUI: with the sidebar hidden, the pointer resting
  on the window's leading 10 pt brings it out over the page after 0.07 s on that spring, 5 pt from the window's edges
  with 12 pt corners and AppKit's border, and it goes once the pointer is 16 pt past it (`hover-sidebar`, 0.3 %, a
  pointer step at a place in the window, as the edge has no accessibility element). ⌘S with it out pins it: it moves
  from where it floats into its place on the sidebar's curve (0.08 s), over the page, keeping its corners and the
  Space's theme behind it while its border fades (0.16 s), and the page makes room beside it (AppKit's
  `isSidebarOverlayPinning`); it vanished and slid in from the window's edge before. Recorded at 120 fps against
  AppKit from Reveal Tab in Sidebar then ⌘S: both keep the sidebar in sight and settle the same way. Its
  resize handle reaches 16 pt past its edge into that zone, the line on the inner strip, and resizes it where it
  floats from where it was taken (dragged narrow it stops at the default width instead of hiding, as AppKit's only
  hides a docked sidebar): `hover-sidebar-resize` 0.2 % (pointer: rested on the edge, then taken 8 pt past the
  sidebar and carried 60 pt; both widen to 288 pt).
  Tabs ▸ Reveal Tab in Sidebar brings it out until the pointer moves, a pinned tab's closed section opened and the
  tab's row scrolled into view (`reveal-hidden`, `reveal-tab` 0.2 %, `reveal-pinned`). The sidebar on the right:
  see Sidebar Position under Settings below (`sidebar-right` and the steps after it).
- Sidebar resizing: snap to the default within 14 pt, double click restores it, below 82 pt hides it, at most
  500 pt, haptics (`BrowserNativeResizeHandle`). GPUI: all of it, the trackpad's alignment tap as the width snaps
  included, and the handle's line once the pointer has rested on the edge (0.5 s) or while it drags.
- Several windows (`BrowserProfileWindowGroup`). GPUI (`window/windows.rs`): File ▸ New Window (⌘N) opens one
  beside a profile window, at its size 28 pt right and down, on its Space with its sidebar width, the command bar
  open and no tab shown. It comes from the active profile window, else the profile window that had the keys last,
  else the first one open; an incognito or Blank Window comes from the active browser window of any kind, else the
  first profile window (in the background, where no window is active, all three come from the first window). Only a
  top above the display's visible area is pulled down (and up again to its bottom when taller), as
  `constrainFrameRect` does; nothing pulls a window back from the right or bottom edge. From a full-screen window,
  or none, the new one is centered at 1360 × 860 (full screen in the first case), as `NSWindow.center` places it: a
  quarter of the free height above, rounded down; an installed site's window is centered the same way. The
  profile's first window opens where it was left, from the frame the Mac app keeps under its autosave name (the
  defaults key `NSWindow Frame OpenArc Window Default`, the runtime suffix after it, as `x y width height` and the
  screen's visible area in Cocoa's whole points), else at 1360 × 860 centered on the primary display; it writes the
  same key on every move and resize (`window/screen_frames.rs`), so either interface reopens the other's frame. With
  only incognito windows open, File ▸ New Window opens that first window again on the saved session. Steps
  `lone-incognito-window` 0.4 %, `lone-incognito-first-closed` 0.4 %, `lone-incognito-new-window` 0.2 % (both at the
  kept frame), `lone-incognito-closed` 0.2 %, `first-window-frame-restored` and `first-window-frame-centered` (both
  copies quit and start again, with and without a kept frame: the same launch frames and the same kept strings),
  the frames alike. Each window keeps a session of its own with the same Spaces and tabs
  and its own selected Space and tab; a change in one shows in the others at once (`Session::follow_peer`), and only
  the first saves it. A tab's page moves to the window that picks it (the engine's `attach_page`; on Linux it closes
  there and loads anew); the other keeps the row. Engine events go to the window whose page they are about. Closing
  a window closes its pages; the windows besides the first come back at launch from the Mac app's own record
  (`browser.windows.additional`, `restoreWindowsOnLaunch`), and the Window menu lists each by its title (the
  Space's without a tab). The front window sets the menus and takes the control file's commands (`windows` lists
  the windows). Steps `new-window` 0.9 %, `new-window-bar-closed` 0.2 %, `new-window-tab` 0.2 % (the first window
  0.1 %), `new-window-closed` 0.1 %, the frames alike. The Window menu lists the windows oldest first: AppKit
  lists them anew, front first, each time GPUI sets the menus, and `openarc-native` puts them back in the order they
  opened (`window-menu-order`, the same items in the same order). A sidebar tab let go outside its window goes to
  the window on top at that point, as the screen says (another app's window over it counts as none): a window of the
  profile shows it, its page coming along; a Blank Window opens its address as a tab and a Today tab leaves the
  window it came from. Let go where no window of the app is, it opens in a new Blank Window there (40 pt left of
  the point, its top 20 pt above, at its window's size). Steps `tab-move-out` 0.1 % (the new window at the same frame,
  the first window 0.1 %) and `tab-move-to-window` 0.1 %, real pointer drags; in that run the window behind lay under
  another app's window at the drop, so both copies opened a Blank Window there too. A drop onto another window of
  the app shows the tab there in both (`tab-move-to-window` 0.1 % after the small window's front steps, 2026-12-08;
  the drag raises the copy's windows until its window is the topmost one at the drop point). A tab let go on another window's
  sidebar goes before the row under the point, and a Today tab's live page moves into a Blank Window without loading
  again (the engine's page handed over; `tab-move-out`: neither copy's page reloaded, by its document's start through
  DevTools). A drop on the line the tab already holds shows it there too (AppKit showed it only after a move), and the
  window the page left shows its faded picture, which brings it back on a click, with the search prompt in its
  address row (`tab-move-to-window` 0.2 %, its first window 0.8 %, front run 2026-12-08). Two picked tabs
  (Orange shown, Google added with Command) go to the other window together (`tabs-move-to-window` 0.2 %,
  its first window 0.4 %, pointer, 2026-12-10): let go in the other window's list they land at the drop and the first
  of them in the list's order shows there, its page coming along, as AppKit's `acceptTabs` does (GPUI had dropped
  them as tabs of its own list, showing none of them). ⌘` is the system's and stays unchecked (it needs the copy in
  front).
- Blank windows (`BrowserWindowMode.blank`). GPUI: File ▸ Blank Window (⌃⌘N), and a tab dragged out of every
  window, open a window of the profile outside its Spaces with a session of its own that nothing saves, its tabs
  under This Window, its title Blank Window; before anything is typed its command bar offers the profile window's
  latest pages after its own. Steps `blank-window` 1.6 % at the same frames with two windows open (the command
  bar's suggestions: the profile window's pages by when they were last used; AppKit lists Gray and Green where GPUI
  lists Blue and Google), `blank-window-page` 0.1 %, `blank-window-closed` 0.1 % (2026-12-08). AppKit's Blank Window
  had offered only the profile's history, never its windows' tabs (it joins no window group), and nothing once the
  engine held its History file locked, as it does after its first write of a session, before the window's own
  history index was read: after the copies were started again in the run, `blank-window` showed an empty bar
  (4.2 %). It now reads the profile windows' tabs (`profileWindowModels`), and the core reads a copy of the locked
  file until the index is built.
- Small window (the standalone `BrowserPeekPanel`). GPUI (`ui/small_window.rs`): File ▸ New Small Window (⌥⌘N) first
  asks where to go in a command bar 490 pt wide, 20 pt from the visible area's top right corner, above every window
  (`BrowserLittleWindowLauncher`; Escape or a click elsewhere closes it), then opens the page in a small window in
  that corner (its share of the visible area, 1185 x 832 pt on a 1728 x 1084 pt one, 820 x 640 pt at least); its bar
  has the window controls, the address pill with the host, Copy Link and the extension and split buttons, and Open in
  <Space> ⌘O, which opens the page as a tab of the front window and closes the small window. An Option-Command-click
  opens a link in one when the person set it so (the shim's `openURLString:disposition:userGesture:`; unchecked, as it
  needs a real click with the keys held). Steps `small-window` 0.3 % at the same frame (the page typed into the bar),
  `small-window-opened-in` 0.1 %. Open in's chevron shows the Space picker 4 pt inside the window's top right corner
  (a search field over a row per Space with its tinted tile, the shown one highlighted, ↑ ↓ Return and Escape), and
  the Space chosen takes the page as a tab: `small-window-space-picker` 0.4 %, `small-window-opened-in-space` 0.2 %
  (the page loads anew there, so its row shows the host until the title comes); ⇧⌘O shows the picker too. ⌘F
  opens the find bar over the page's top trailing corner as in a tab, and View ▸ Zoom In, Zoom Out and Zoom to Actual
  Size (⌘=, ⌘-, ⌘0, `ui/zoom.rs`) zoom the page through the browser's steps, the new zoom in a note at the page's top
  trailing corner for 4.8 s in the bar's color. `small-window-find`, `-find-typed` (1.5 %), `-find-closed`: GPUI's
  find bar opens, finds and goes; the background AppKit copy's panel takes none of these keys, so its side shows the
  page unchanged. `small-window-front-zoomed`, `-front-find`, `-front-reset` (pointer, each copy brought to the
  front): GPUI's page zooms with the note and opens the find bar, while the AppKit copy's panel still took neither
  (activation brings its browser window forward), so the comparison is against `BrowserPeekPanel`'s code. Chrome's
  own zoom bubble, which came up over GPUI's page as the engine's answer to the shell's `setZoomLevel`, no longer
  shows: the engine keeps it from OpenArc's pages (`zoom-bubble.patch`, [chrome-engine.md](chrome-engine.md));
  `small-window-front-zoomed` 0.6 %, GPUI's note alone at 110 % (2026-12-08). The background `-zoomed` steps reach
  neither copy. A
  small window not in front for the time set in Settings ▸ Links (12 hours unless changed, never with Never) closes,
  looked for every minute as the Mac app's `sweepSmallWindows` does (unit test of the rule). Left: the launcher's own
  curve and look, unchecked (the step captures the small window); links from other apps, which go through link
  rules.
- Peek (`BrowserPeekPanel` over a window, Shift-click). GPUI (`ui/peek.rs`, `window/peek.rs`): the shim takes a
  Shift-click's new-window link (`browser.settings.peekEnabled`) to the window whose page it is; the card is a clear
  window of its own over the page's column, the window's child, 0.804 of the page wide and 4 pt shorter, with its
  host, Close, Open in Split View and Open as Tab (⌘O) in a 36 pt bar. It springs out of a 133.5 pt strip of its top,
  as wide as the page, around the pointer (stiffness 657.7, damping 44.37) and back into it, fading, on close
  (779.82, 49.99): Escape, ⌘W, Close or a click beside it. The page behind steps back (0.9881) and dims (0.3) as a
  picture the engine takes of it (`capture_preview`), on the other spring; the window shows the live page again once
  the card has gone. Steps `peek-open` 0.3 %, `peek-closed` 0.1 %, through the copies' DevTools ports
  (`parity/cdp.mjs`: a Shift-click in the background). The card's page shows scaled by the compositor while it
  springs (`NativeView::set_scale`, `patches/0015`: the view's layer and its hole scale together, so the page lays
  nothing out anew), and the page behind steps back and dims as itself at once. Curves: in place 167 ms after its
  first frame in both (it was 474 against 363 ms after the click). The card waits unseen (its window at no opacity,
  still on screen, so its page draws) until its page's document arrives, 30 ms on, at most 250 ms, then springs out
  with the page drawn: no dark card frames, where AppKit's first frames show its card dark (`peek-open` 0.3 %; the
  motion starts 259 ms after the click against AppKit's 192 ms in the last run, which varies by run). Another tab takes the card off the screen with its page, as AppKit's
  `hideForOtherTab`, and its tab shown again brings it back in place without the motion (`peek-other-tab` 0.4 %,
  `peek-tab-back` 0.5 %, the card hidden and back in both). Open as Tab's menu (a right click on it, or ⇧⌘O) lists
  the window's Spaces under Open In with their icons, and the one chosen takes the page as a tab. ⌘F finds in the
  card's page and the zoom commands zoom it, the note at its top trailing corner. `peek-find` shows GPUI's find bar
  in the card (the background AppKit card takes ⌘F as nothing and Escape then closes it). The browser window's zoom
  commands zoom the card's page while a card shows over the shown tab, as AppKit's card takes them (the window's
  View ▸ Zoom In through the control file: the card's page at 110 % with its note at the card's top trailing corner,
  where AppKit's shows). With the copy in front the keys zoom GPUI's card too: the card, a GPUI panel, became main
  once key, and GPUI counted only plain windows as the active one, so the menus validated against no window and
  View ▸ Zoom In stayed off (`patches/0020-macos-active-panel.patch`). `peek-front-zoomed` and `peek-card-zoomed`
  (pointer: a click into the card's page, then ⌘=) now read 110 % and 125 % in both cards, with the note alone:
  the rebuilt engine shows no zoom bubble of Chrome's in GPUI's card (`peek-front-zoomed` 0.5 %, `peek-card-zoomed`
  0.7 %, 2026-12-08).
  The background check uses separate hosts because Chrome shares zoom across pages on the same host. With the
  card open, `peek-origin-in` (⌘=) zoomed the card to 110% while the tab stayed at 100%. `peek-origin-reset`
  (⌘0) restored the card to 100% in both interfaces (2026-12-13).
  Open In's menu is unchecked live. Undo, or Restore Last Closed Tab, opens a closed card again on the
  page it showed ("Undo Close Peek", checked in GPUI). With Settings' Peek for links from pinned tabs to other sites
  on, a pinned tab's or a Favorite's clicked link to another site than the one it shows and its pinned one opens in
  Peek and the tab keeps its page (`peeks_link`, the Chrome engine's `peeksLinkToURLString:`, the core's
  `peeks_link_from_pinned_tab`); `pinned-peek` 0.3 % (the card over the page in both, 2026-12-10). The shell's
  WebKit pages ask too, for a link activated in the main frame (`decidePolicyForNavigationAction`,
  `set_peeks_link`). A tab with a
  card, shown or put away, shows the card's site in a badge 20 pt across centered where its close button goes (a
  globe without the site's icon), while the close button does not show, as AppKit's row: `pinned-peek-badge` 0.2 %
  (Orange shown, the card put away with Green), `pinned-peek-again` 0.2 % (2026-12-10). With WebKit the active
  engine no card opens in either interface (Peek needs the Chrome engine): the link
  stays in the tab in both (`pinned-peek-bgclick`, a background click into the window, 4.5 % for the address bar's
  developer stripe AppKit shows). The shell's WebKit pages beside a Chromium engine (a site rule's) ask, under the
  id the windows know them by (`switching::webkit_page_id`), and so do AppKit's now (its WebKit tabs never asked:
  `BrowserWebKitPage`'s link policy asks `webKitPage:peeksLinkToURLString:`): with the fixture's site sent to
  WebKit by a site rule and the Chrome engine active, `webkit-peek-bgclick` opens the card over the pinned tab in
  both, 0.2 % (2026-12-11). The copies' WebKit pages had shown
  nothing for the fixture's host: the Mac app lacked `NSAllowsArbitraryLoadsInWebContent`, so App Transport
  Security failed every http page but localhost and IP addresses (-1022), in both interfaces' WebKit tabs; fixed in
  the app's Info.plist (`pinned-peek-read` now reads the page in both, 2026-12-10).
- Incognito windows. GPUI: File ▸ New Incognito Window (⇧⌘N) opens a window of its own session beside the front
  one, which nothing saves and the profile's windows do not share; its pages keep no data (the engine's ephemeral
  pages, through the shim). It is a dark slate without Spaces: Incognito Tabs heads its tabs, the dock has no
  Spaces, the command bar asks where to go. Steps `incognito-window` 0.4 %, `incognito-page` 0.1 %,
  `incognito-closed` 0.1 %. Only the Mac: the Chrome engine on Windows and Linux has no ephemeral pages yet. AppKit
  brought the incognito window to the front after `--no-activate`; it stays behind now, as its other windows do.
- Full screen: with the sidebar hidden the page fills the screen without insets or corners (`pageFillsScreen`), and
  the hover sidebar floats out over it. Unchecked live: full screen takes a desktop of its own on the person's
  screen.
- Web-app windows (`BrowserWebAppRootView`). GPUI (`ui/web_app.rs`): the app's launcher starts the browser with
  `--web-app-bundle=<bundle>`; the shell reads the bundle's `Info.plist` as the Mac app does (core:
  `web_apps::web_app_configuration`) and opens the app's window alone, 1120 x 760 pt centered: its page in a rounded
  frame 8 pt inside the window, under a 28 pt toolbar with the window controls, Back, Reload (Stop after 0.5 s), the
  page's title (or its whole address with View ▸ Always Show Full URLs) in the middle, Extensions and More; in full
  screen the toolbar goes unless View ▸ Always Show Toolbar in Full Screen. The app's own menus (App Info, Open in
  Browser, Close Window ⌘W, Refresh and Force Refresh, View History) and More's menu (App Info, Copy URL, Open in
  Browser, Uninstall, which moves the bundle to the Trash and quits). The Dock shows the app's icon; the session stays
  in memory; a page the site opens shows over the one that opened it, and the window closes with its last page.
  Steps `webapp-window`, `webapp-link` (a click on the page's link: Back turns on, the title follows), `webapp-back`
  0.05 %; `webapp-menus` alike but for Enter Full Screen (GPUI's sits in View) and GPUI's window list. More's Zoom
  (the engine's zoom level per site, through the shim: `zoom_level`, `set_zoom_level`), Print and File ▸ Print (⌘P,
  the engine's print preview), Find… and Edit ▸ Find (⌘F, ⌘G, ⇧⌘G, the browser window's find bar over the page)
  and Cast…, with AppKit's titles and states: `webapp-zoomed` 0.1 % and `webapp-zoom-reset` 0.2 % (More's items
  listed alike in both, then Zoom In and Zoom to Actual Size), `webapp-find` 0.4 %, `webapp-find-typed` 0.5 %,
  `webapp-find-closed` 0.2 %. Cast opens the Chrome engine's Cast dialog over the page in both interfaces (the page
  contract's `cast`, chrome-engine.md). The AppKit title no longer cuts "Peek" to "Pe…"
  (its width is the cell's, which counts the label's insets). Both interfaces mean the app to quit with its window
  (`applicationShouldTerminateAfterLastWindowClosed`, GPUI's last window): on the Chrome engine the engine's hidden
  host window stays on screen, so AppKit's rule never fired; both now quit explicitly when the window closes. A
  copy started with `--remote-debugging-port` (every copy of this check and of the smoke test) outlived its quit:
  Chrome without a start-up window keeps running for its DevTools client until `Browser.close`. The engine's quit now
  lets go of that hold itself (docs/chrome-engine.md), so neither interface sends `Browser.close` on the Mac any more:
  a browser copy's Quit ends every process within a second (2026-12-08, rebuilt engine: AppKit 0.3 s, GPUI 0.6 s
  after Quit in the warning), and a web app's ⌘Q or closed window too, and a cookie set a second before quitting is there after the relaunch (`webapp-closed`: both
  apps gone at once). A close click asked AppKit to close the window from inside an update of the app, where GPUI
  can't reach the app for the window's close handler and closes the window without it: the app quit only once its
  last window had gone, so with the Boost editor open it stayed, its windows hidden (browser windows lost their
  handler's session hand-off too). `platform::perform_close` now waits until no update holds the app; checked with
  the Boost editor open, the app quits at once.
  - Extensions (`ui/web_app/site_controls.rs`): the browser window's site control center (`SiteControlsHost`, which
    both windows implement), its card centered under the button and its arrow's tip on the button's bottom edge, as
    AppKit's popover sits; the app profile's extensions with their popups and menus (`window/extensions.rs`), the
    site's Boosts, settings and connection, Share, Capture Full Page and "…". An address it links to (Manage, Add
    Extension, All Site Settings, an extension's page) opens in the app's window over the page, as AppKit's web-app
    model opens a tab, so it reads the app's own profile. The keys work as in the browser window, as AppKit's web-app windows run
    the same model's tools: New Boost and a Boost's arrow open the Boost editor beside the window (`BoostsHost`,
    the app's pages running their site's Boosts as each document starts), Capture outlines part of the page with
    its card (`AreaCaptureHost`; no New Easel, as the app's window has no Easels), Reader, Dark Mode for This Site
    (the app's pages follow Adaptive Dark Mode as they load and as the appearance changes), Summarize and the video
    viewer (`PageToolsHost`), Notify Me and New Boost from Description in their sheets; Manage Boosts is off, as the
    window has no Library. The Extensions button shows itself selected while the panel is open, and the panels go
    with the window. Steps (the run's apps load the smoke test's extension): `webapp-extensions` 5.6 % (65–72 %
    with the solid card and the keys off; the rest is the panel's glyph edges), the card's frame and place AppKit's
    to the point; `webapp-extensions-selected` 1.8 %, `webapp-dark` and `-dark-back` 0.2 %, `webapp-capture`
    0.4 %, `webapp-new-boost` 2.1 % (the editor beside the window). AppKit fixes from the comparison: its web-app
    window enabled New Boost, Notify Me and New Boost from Description but opened nothing for them (the editor and
    the sheets were the browser window's), and Manage Boosts did nothing there; the window now opens the editor and
    the sheets (`BrowserBoostEditorPresenter`, shared with the browser window), and Manage Boosts is off without a
    Library (`canViewBoosts`).
  - File ▸ Install Current Site as App… (`window/web_app_install.rs`), shown only for a website whose page names a web
    app manifest: once a page has loaded, the core's script (`web_apps/manifest.js`, the one the AppKit tabs run too)
    reads it through DevTools; the item asks for the name in AppKit's sheet (the manifest's name first), makes the
    icon from the manifest's (else the favicon) as AppKit draws it, and the core installs the bundle
    (`web_apps::install`, AppKit's `BrowserWebAppBundleInstaller` rules: names, `Info.plist`, `~/Applications/OpenArc
    Apps`, a site installed again replaces its app), signed ad hoc, then opens it. Steps `install-page` 0.2 %,
    `install-site` 0.0 % (the sheet, same place), `install-page-back` 0.2 %. Checked by the core's tests in a temporary folder; the live run stops at the sheet,
    since the installed app would open and come to the front. AppKit fixes from the comparison: the item never showed
    on the Chrome engine (the manifest was read only from CEF tabs; it now runs through the page's DevTools), and
    Back from a tab's first page went to the blank page the tab was made with (a Chrome page keeps it as its first
    entry), as ⌘[ in a web app's window did.

### Sidebar header and site controls

- `BrowserSiteControlsNSView`: back, forward, reload/stop (stop after 0.5 s of loading, 0.1 s dissolve), the URL
  button, copy URL with its check animation (0.4 s in, 1.2 s held, 0.3 s back), the site control center, Split
  View, toolbar customization (`BrowserToolbarCustomization`), extension buttons. GPUI: `openarc-chrome` reads
  the profile's extensions and runs an action through the engine framework's `OpenArcCopyInstalledExtensionsJSON`
  and `OpenArcRunExtensionAction`, the calls the Mac app makes; the pinned ones (`pinnedExtensionIDs`, the Mac
  app's setting) stand before Copy Link with their icons as the row's actions show, their menu is the Mac app's
  (Site Access shown, Remove from OpenArc, Pin/Unpin, Manage Extension), and an action's popup opens in a titled
  panel 40 pt in and 10 pt down from the window's corner, sized to its page (25–800 by 25–600 pt) with the active
  tab answered to `chrome.tabs`. Checked live with an unpacked extension (`--load-extension`): listed, pinned,
  its button and menu show, and after a click into a page its action opens the popup, which reads the page shown
  through `chrome.tabs`. The Chrome engine runs an action on the page the person was last in
  (`extension_bridge.mm` on main), so before any page has had focus an action does nothing. Back, Forward, Reload
  and Stop, the address and Copy Link are the header's (see the tooltips and current-URL rows); the Split View button
  and toolbar customization show only in the site toolbar, the next item.
- The site toolbar over the page (⇧⌘D) and the bookmarks bar (`BrowserBookmarksBarNSView`). GPUI
  (`window/site_toolbar.rs`, `toolbar_customize.rs`, `bookmarks_bar.rs`): View ▸ Show/Hide Toolbar, Customize
  Toolbar… and Show Bookmarks Bar (⇧⌘B, checked) work, on AppKit's settings (`siteURLToolbarEnabled`,
  `toolbarConfiguration`, `bookmarksBarVisible`). The toolbar holds the stored items in their order (the core's
  `toolbar` rules, its standard items, palette, symbols and spans, which the Swift toolbar now uses too): Back,
  Forward, Reload/Stop, Copy Link, the address (centered; a long domain loses its start,
  the full address of Show Full URL and one without a site their end, `page_link::fit_address`), the
  pinned extensions and plugin buttons, Split View (its menu in a split), the site control center (its popover hangs
  from the toolbar's button) and any command of the palette. The sidebar's header leaves out the navigation buttons and
  the address row meanwhile, the page and everything placed on it (prompts, the find bar, the zoom note, the split
  panes, captures) start below the bars, and both bars appear at once and fade on the sidebar's curve. The toolbar's
  and the address's menu are AppKit's item for item. Customize Toolbar… outlines the items (flexible spaces dashed)
  and shows the palette 8 pt under the toolbar (its hint, the tiles, Restore Defaults and Done), drawn in the window
  where AppKit's is a child window. The bookmarks bar lists the bar's bookmarks and folders (icon, 12.5 pt title, at
  most 220 pt), the » button with the rest, the star (filled for a bookmarked page); a folder opens its 280 pt panel
  under it, a folder in a panel its own beside its row, moving along the bar switches folders; items and the bar have
  `BrowserBookmarkInteractions`' menus (open in a tab, small window, split, incognito; Edit… and Rename… in the
  bookmark editor, a native sheet of the same fields; cut, copy, paste, delete; Add Page…, Add Folder…, Manage, Hide);
  bookmarks drag between items and into a folder's middle half, which opens after 0.45 s (the core's
  `bookmark_drop`, used by both interfaces). Steps (the `BAR_STEPS`, run by name with their bookmarks fixture):
  `site-toolbar` 0.3 %, `bookmarks-bar` 0.4 %, `bookmarks-folder` 0.6 % (AppKit's panel composed into its window),
  `bookmarks-folder-closed` 0.4 %, `toolbar-customize` 2.5 % (the palette's glyph edges), `toolbar-customize-done`,
  `-hidden` 0.2–0.3 %. Items and bookmarks drag with the real pointer now that the window keeps its title bar
  strip's presses (`toolbar-item-moved` 2.5 %, `toolbar-item-removed` 7.4 % -> 2.5 %, the palette's glyphs, and
  `bookmark-moved` 0.4 %): an item let go over the page leaves the bar as anywhere else, a layer over the page taking
  the drop while the toolbar is customized. Escape closes the last folder panel while the page has the keys, a local
  key monitor of the window as AppKit's `startDismissMonitors` (`bookmarks-folder-escape` 0.4 %, as closed). On
  Windows and Linux a page is a child window that covers the window's drawing, so each page holder leaves out what
  the window draws over it (`platform::over_pages`: the panels, the palette, the tab switcher, the floating sidebar
  and the link pill mark themselves, and the holder's window region or X shape cuts them out), and they show and
  take clicks there.
- Current-URL action visibility (0.15 s in, 0.12 s out), the trailing URL mask. GPUI: while the pointer is over the
  sidebar of the key window, Copy Link (⇧⌘C) and the site's controls (AppKit's drawn glyph) fade in at the address
  row's end and the address fades out before them. The address itself turns transparent over the 16 pt before them
  (`ui/fade.rs` over GPUI's `ContentFade`, patch `0026-content-fade`, as AppKit's gradient mask), so the row and a
  blurred window background show through; a color painted over the address showed as a dark band behind the actions
  with the blurred background on. Without a page the search prompt and its magnifier slide in
  from where the address started, and the address slides back from where the prompt was, the magnifier leaving past
  the row's edge (0.2 s; `address-slide-out`, `address-slide-in` 0.1 %, both curves within a frame or two).
- The site control center (`BrowserSiteControlCenterViewController`), from the site button and View ▸ Open
  Extensions (⌘E). GPUI: `ui/window/site_controls.rs`, a popover window whose arrow points at the site button and
  whose card is the Mac app's layout to the point: Share (the system's picker), New Boost, Capture Full Page (the
  page through DevTools' `Page.captureScreenshot` onto the clipboard), Reader, Dark Mode for This Site, Summarize
  and Notify Me, lit while on; the extension tiles with Manage and Add; a row per Boost of the site that turns it
  on or off, with its arrow to the editor; the site's settings with a menu of values each (the blocker, remembered
  camera and microphone answers, the Chrome engine's content settings through the page's
  `contentSettingForURLString:kind:`, Developer Mode), kept where the Mac app keeps them; the connection chip with
  the certificate sheet; and "…" (Clear Cache, Clear Cookies of the site's address, Developer Mode, Format JSON
  while the site is in it (`OpenArcJSONViewer.js`, the Mac app's own script both run once a page in Developer Mode
  has loaded: a JSON document shows as a tree whose objects and arrays fold, with Formatted and Raw above it, on
  every engine; `browser.settings.formatsJSON`, on unless turned off; `json-viewer`, by name), Manage Boosts,
  New Boost, New Boost from Description, Show Video Viewer, Manage, Add Extension, All Site Settings). The address
  row's actions stay shown while it is open, which may have the keys after a click in it (AppKit's
  `extensionPopovers.isPresented`), and every way it closes gives the browser window the keys back once the update
  that closes it has ended: from inside the window's own update (its "…" menu, a setting's menu, its button) the
  window could not be reached and kept no key window, so the actions stayed hidden until a click. Checked with the
  copy's `makeKeyAndOrderFront:` watched in lldb: none for the browser window on close before, one after; the hover
  itself needs the app in front, unchecked live here. The other popovers that give the keys back as they close (the
  theme editor, the icon picker, the + menu, the Boost editor, the area capture) do it the same way. The rules
  are the core's `site_controls`. On the Mac the window server grows its whole window (glass, shadow and rim with
  the card) from its arrow as it fades in and shrinks it back as it goes, with `_NSPopoverWindow`'s own window
  animation (types 18 and 19, anchored at the tip, `oa_native_popover_appear`); scaling only what the window draws
  left the shadow and rim in place while the card grew inside them, so the buttons seemed to fly in on their own. It
  leaves the keys with the browser window, and goes on a click elsewhere, Escape or the app going to the
  background. Page tools (`ui/window/page_tools.rs`) evaluate the Mac app's `OpenArcPageTools.js` with
  Readability, poll Reader and the video viewer as the Mac app does, and apply Adaptive Dark Mode per site through
  DevTools (`Emulation.setEmulatedMedia`, `setAutoDarkModeOverride`) as each page loads, or the page script where
  an engine has no DevTools, and again on every open page as the appearance changes. The shell follows Settings ▸
  Appearance (`browser.settings.appearancePreference`) as the Mac app applies it (`platform::set_app_appearance`:
  `NSApp.appearance` on the Mac; on Windows and Linux every GPUI window's appearance, GPUI patch 0032, applied at
  launch too, the system's title bar keeping the system's; the control file's `appearance`): checked live on the
  article page with Adaptive Dark Mode
  on, which turned light and dark again with the appearance. The card shows the popover's own material behind it: on the Mac the popover's
  window holds the glass `NSPopover` draws on macOS 26 (an `NSGlassEffectView` of the popover's variant, shaped to
  the card and its arrow, `oa_native_popover_material`; the popover material in a mask of that outline before macOS
  26), so it blurs what lies behind as AppKit's does. On Windows 11 (22H2 and later) it stands on the system's
  acrylic as Windows' flyouts do (`platform::popover_acrylic`, `DWMSBT_TRANSIENTWINDOW`, dark or light with the
  card), without the arrow, the system rounding the window and the card's fill at half its strength over the
  material, the card where it was below the button; the control center checked on the laptop (2026-12-10), the icon
  picker built the same way. Linux keeps the solid fill. The popover's window
  gives the window server that outline as its corner mask (`_cornerMask`, as `_NSPopoverWindow`'s frame does), so
  the shadow and the light rim of a key popover follow the card and its arrow; without it a popover that took the
  keys showed a thin outline along the window's rectangle, outside the card's corners. Checked: the window answers
  the outline (236 × 338, as AppKit's answers its own); the key look itself needs the app in front, unchecked.
  The glass always shows its active look, whether or not the popover, the window it points from or the app has the
  keys, as the shell's other materials keep `NSVisualEffectStateActive`: the popover's window answers
  `_hasActiveAppearance` with yes. Following the window it points from made the glass lighter and more blurred
  whenever that window was not key. The keys stay the popover's own when it takes them, for the fields of the
  others. Checked in a background copy, the browser window answering `_hasActiveAppearance` no and then yes in lldb:
  the popover's glass was the same to the pixel, where it had followed before. `site-controls`,
  `-reader-open`, `-dark-open`, `-lit` (the panel, Reader and Dark Mode lit) 5.4–5.6 % (6.6–6.8 % with the solid
  fill), nearly all of it glyph edges of the panel's dense text and its symbols at 1x; `site-controls-reader` and `-dark` 0.15 %. Curves
  (`site-controls-open-motion`, `-close-motion`), measured with the earlier scaling of what the window draws: open
  started with AppKit's frame and peaked within about 10 ms of it, settling some 60 ms sooner; close spanned 92 ms
  in both. Not measured again since the window animation became the system popover's own. Summarize streams Apple Intelligence's summary into
  Reader's head, or into a card over a page without an article, with the Mac app's prompt (**Apple Intelligence**
  below; Notify Me and New Boost from Description open their sheets from `ui/window/page_extras.rs`). On Windows and
  Linux the Chrome engine's site settings show as on the Mac: the values Chrome remembered that differ from the
  profile's default (`page_content_setting`), with camera and microphone read from Chrome too (the shell's prompts
  answer Chrome's, which remembers them; the Mac keeps its own answers), and JavaScript and Cookies and Site Data
  where the engine tells them (the core's `site_controls`; AppKit lists neither). The control file answered
  `site-settings` on one line only, which once hid every row but the first; steps `site-settings-listed`
  (Window Management Allowed, Notifications Blocked after the prompts), `-changed` (camera and JavaScript set from
  the panel's menus, read back from the engine) and `-reset` pass on both. Left: on Windows and Linux DevTools and
  the native popover motion. AppKit's own popover fix from the comparison: its connection
  chip cut the last letter of "Not Secure", and a popover shown again while it was still closing came back
  without its place in the accessibility tree (`BrowserNativePopover` now waits for the close to end).
- The built-in blocker (`BrowserContentBlocking.swift`). GPUI: `content_blocking.rs` keeps the core's blocker with
  the Mac app's settings and lists (its last download in Application Support, else the app's copy) and hands it to
  the Chrome engine through the shim's `setRequestFilter:` before the engine starts; every frame's new document runs
  the lists' hiding styles before the site's Boost, as the Mac app's tabs run them. The control center's Ads and
  Trackers row reloads it. `blocked-page` 0.1 % (an ad picture, an ad slot and a tracker pixel, none of them shown or
  loaded in either). Windows and Linux block the same way: the Chrome engine's table there (`openarc_embed.h`,
  version 7) takes the same filter (`set_request_filter`, `embed_content_blocking.cc`) and asks for each frame's
  scripts as its document commits (`document_scripts`: the hiding styles, the site's Boost, the userscripts), with the
  lists the build lays out beside the engine (`blocker`). Left: list downloads stay with the Mac app, which shares the
  folder (Windows and Linux use the lists the build ships). Neither interface counts what it blocked.
  An ad blocker per profile (Settings ▸ Profiles, both interfaces): a profile with an ad-blocking extension (the
  core's list of known ones, `content_blocking::profiles`) shows an Ad Blocker pop-up (the built-in blocker, each
  such extension, None), and its row says when several run there. Choosing one turns the profile's other
  ad-blocking extensions off (the Chrome engine's `OpenArcSetExtensionEnabled`) and, for an extension or None, keeps
  the Ads list off for sites open only in those profiles (`exempt_hosts`, checked each second,
  `adBlockerOffProfiles`). Tracker and cookie banner filters keep their own settings. On Windows and Linux the
  engine cannot toggle extensions. Choosing an already enabled extension turns off the built-in Ads list. If
  the engine cannot enable the selected extension, the current blocker stays on. WebKit keeps app-wide rules.
- Chrome button press spring (0.23 s / 0.72), hover ease-out 0.1 s. GPUI: both, with AppKit's press effects
  (compress, turn, nudge) and Reload and Stop dissolving into each other; Copy Link's link turns into a check (0.4 s,
  the check arriving after a pause), held 1.2 s, and back (0.3 s), as AppKit's.

### Rows

- Row look: favicon (`BrowserFaviconNSView`, the favicon cache) instead of a letter; title with a host caption;
  custom icons (Change Icon); renamed titles; muted and crashed states; selection color. GPUI: site icons (see the
  window's row above), Change Icon's symbol or emoji, renamed titles, the speaker of a tab with sound and the
  selection's fill; a site in Developer Mode (`localhost` and `127.0.0.1` unless turned off, or a site the control
  center turned it on for) shows its host and port under the title, as AppKit's row does (unit test; the fixture
  keeps its pages out of Developer Mode). A crashed page shows on the page itself, not in its row: see the sad tab
  under **Over the page**.
- Press scale to 0.985 with a bounce (spring 0.2 s / 0.5); hover and selection backgrounds at once. GPUI: the same
  spring on every row and tile (`row_press`), the backgrounds at once. AppKit scales the row's layer, so the title
  keeps the cut it has at rest and the row's subviews (close button, speaker, Peek badge, unread dot) shrink with it;
  the shell cuts the title at the row's width at rest and draws it smaller (`row_title.rs`) and scales the controls
  about the row's middle. Laid out again at the smaller size, the title used to cut at another character while held
  ("Shopping Cart - Cert…" to "…Cer…") and the controls stood still. A plain press on a tab not shown shows it at once, as AppKit's
  `selectOnPress` (the shell showed it on release); the tab shown still renames on release and a picked row waits.
  `tab-row-press` (a press held 2.5 s in the background through cua-driver's window-scoped drag, `press_hold`, on a
  long title playing sound): 0.2 % held, the cut the same at rest and held in both copies and the speaker shrinking
  with the row (`tab-row-press.band.png`), both curves reaching the press in one frame with the same small settle
  (2026-12-12). At rest AppKit's label still cuts that title one character sooner ("…Ce…" against "…Cer…").
- Close button: cross on temporary rows, minus on pinned ones; the cross-to-minus turn (spring 0.3 s / 0.6);
  title truncation beside it; pressed, its fill darkens and it shrinks to 0.92, it lets go when the pointer is dragged
  off and closes the tab on a release over it. GPUI: the same press (`ButtonStyle::sidebar_close`), which never
  showed: the row's listener that keeps the press from the row ran first and stopped the button's own; a chrome
  button now takes its press from its holder itself (`swallows_press`) and presses again when dragged back over
  (`armed`). The close button shows only under the pointer in the key window, so its press is a pointer-tier check.
  Held, `NSButton` tracks the mouse itself: the hover fill and the tooltip stay as they were while the pointer is
  dragged off and back, and the fill goes only with the next move after the release; GPUI reports no hover while a
  press is held (`pending_mouse_down`), so the button follows the held pointer itself (`tracking` in
  `chrome_button.rs`). A row that slides up under the still pointer after a close takes the hover, as AppKit's do
  (`closed_under_pointer`). `close-button-press` (real pointer): hovered, held, dragged off, back, let go off and
  clicked 0.2–0.4 % each (2026-12-12; GPUI showed no press again on the way back and dropped the fill and the
  tooltip, and the next row stayed unhovered after the close).
  GPUI: two bars turning between the cross and the minus on AppKit's spring; the minus
  on the pinned tab shown with a page of its own, the cross on every other row; none while the row is renamed
  (`pinned-close-hover`, 0.6 %).
- Pinned rows away from their pinned URL: the slash and the URL caption (ease-in-out 0.1 s). GPUI: the slash, and the
  split hover: over the icon its column lights, the title rises for "Back to Pinned URL" (0.1 s) and a press goes
  back to the pinned page; over the title of a tab not shown, the row lights after the icon; the slash goes while
  hovered except over the title of the tab shown (`pinned-icon-hover` 0.9 %, `pinned-title-hover` 0.3 %). With ⌘
  held over the icon the caption reads Separate From Pinned Tab and a press opens the page as a tab of its own at the
  top of the other tabs, shown, the pinned tab going back to its page (`separateFromPinnedTab`; unit test, the
  caption following ⌘ unchecked live: the pointer steps press without keys held).
- Rename in place (`BrowserSidebarRenameNSTextField`), commit and cancel. GPUI: a tab row renames in place from a
  click on the tab shown, a double click or Rename… in its menu; Return keeps a changed title, Escape the old one,
  leaving the field a changed one, and an empty title gives back the page's. A window in the background shows the
  field's selection grey and no caret, as AppKit does. Spaces rename in place too, from Rename Space… or a press on
  the title row of a Space without pinned rows; an empty title gives "Space N" (`space-rename`, 0.3 %); folders from
  Rename… in their menu (`folder-rename`, 0.3 %). A Favorite's tile has no field: its Rename… asks in AppKit's
  alert, Rename Tab, its title filled in (`favorite-rename`, `favorite-renamed`: both copies show the alert and take
  the name).
- Tabs opening and closing, 0.12 s position and opacity (spec). GPUI: rows move to their places, a new row fades
  in, and a closed tab's row fades out where it was while the rows below close up, as AppKit's do.
- Tooltips: 0.43 s on buttons, 1.48 s on rows, the 0.3 s grace and the fade-out (`BrowserNativeTooltipPresenter`).
  GPUI: the same bubble (metrics, shadows, the shortcut's keys) in a panel that takes no pointer, placed and timed
  as AppKit's, on tab rows (with "Double-click to rename" on the tab shown) and their close buttons (`row-tooltip`,
  0.0 %). A panel that shows under the pointer even for a moment takes the hover from the window below, so it
  shows only once it ignores the pointer. The header's back, forward, reload (stop) and sidebar buttons show theirs
  with the shortcut's keys (`reload-tooltip`, 5 %: the current-URL row's site button, which AppKit shows while the
  pointer is over the header). AppKit lists no header button over accessibility, so the hover steps place the
  pointer by the GPUI copy's layout. The footer's Library (beside it) and New Space and Space buttons (capsules
  above them, each Space's Go to Space shortcut, ⌃1 to ⌃4 on the first four by default) show theirs too (`space-tooltip` 1.9 %, `library-tooltip` 4.7 %
  with the downloads tray over the Library button; what differs lies mostly outside the windows, which the hover
  steps capture with the screen around them).
- Row context menus. GPUI: a tab row shows AppKit's menu, item for item, as the system menu on the Mac (Copy Link
  with its shortcut, Share, New Folder, Rename…, Replace Pinned URL with Current, Duplicate, Move to with the Spaces'
  icons, Pin Tab or Remove Pin, the Archive items with their shortcut), and Change Icon…: the picker (Emoji with search and
  categories, Icon of symbols, from the core's `icon_catalog` as the AppKit picker's are; a hand beside the search
  field picks a skin tone among six, which the people and hands take, `emoji_with_skin_tone` with Unicode's
  Emoji_Modifier_Base, kept in `browser.settings.emojiSkinTone`) under an arrow at the
  pointer, the chosen symbol or emoji in place of the site icon, Site Icon to go back. On the Mac the picker stands
  on NSPopover's dark material, in its outline with the arrow (`oa_native_popover_material`; step `icon-picker`,
  pointer, GPUI only, as AppKit's picker opens only in the active app); elsewhere a dark fill. Symbols draw every layer in the one color, as AppKit's template symbols do
  (`openarc-native` rasterizes them with a one-color palette; a hierarchical color dimmed second layers). Mute:
  a tab with sound shows AppKit's speaker between its icon and its title, which mutes it (a crossed-out one plays it
  again), and the menu's Mute or Unmute, through the engine's `setAudioMuted`. The `audio-*` steps play a tone just
  above the level Chrome counts as sound (its page is `audio.html`, muted in the next step); both interfaces show
  the speaker for it. An Easel's row has its own menu (icon, rename, split, duplicate and move, then Remove Easel
  from Sidebar and Delete Easel… with the Mac app's question). Edit Pinned Page ▸ Edit Pinned URL… asks for the page
  in AppKit's alert, filled with the pinned page, and keeps it as the core normalizes it (`edit-pinned-url`, `-away`:
  the slash shows in both, 0.2 %; `-again`, `-back` 0.2 %); Add Split View on the tab shown and Open in Split View on
  another are in the menu as AppKit has them (`window/split.rs` does the rest). On Windows and Linux every menu
  `MenuAnchor` shows is the shell's own (`ui/popup_menu.rs`, under **What GPUI gives and what it lacks**), and the
  alerts and prompts its items ask in are the shell's dialogs (`ui/dialogs.rs`).

### Pinned section, Favorites, folders

- Favorites grid as app tiles with press animation (spring 0.23 s / 0.72), their editing and order.
  GPUI: the tiles above the Space as AppKit lays them out (up to four in a row, two rows, 8 pt apart, a shorter row's
  tiles sharing its width), the page's icon at 18 pt on the field fill, a stronger fill under the pointer, the press
  scale, and a press that shows the page (`favorite-hover` 0.5 %, `favorite-select` 0.3 %). The fixture's two
  Favorites (Red and Teal) are written into its session, as the agent interface makes none. Site icons drawn as SVG
  now show in GPUI too (resvg). A tile's menu matches AppKit's item for item but Open in Split View
  (`favorite-menu`): Close Tab closes its page and keeps the tile, Remove Favorite moves it last among the Space's
  tabs. Closing a pinned tab or a Favorite keeps it, back on its pinned page, as AppKit does. Rename… asks in an
  alert (see Rename in place above). A tile drags as a row does, with a tile-shaped preview. While a tab is over the
  grid it takes the order the drop would give (`window/favorites_drag.rs`, slots as AppKit's
  `BrowserSidebarDragGeometry` finds them: the grid's frames with the tab among them, a full row's bottom 6 pt to
  start a new one), the tab's tile at its place and the others moving there on the list's curve (0.12 s), the grid
  growing a row when it needs one; leaving it puts the tiles back at once and keeps the grid's height until the drag
  ends. A drop lands on its tile, the preview turning into a tile on the way (`drag-to-favorites` 0.8 % held with
  the three tiles in place in both, `-dropped` 0.2 %; the landing ends 99 ms after the release in AppKit, 135 ms in
  GPUI; `drag-favorites-leave` 1.0 %, over the grid and back to the list, and `-dropped` 0.2 %). Several tabs never
  go in together, as the core's plan says. A Space without Favorites
  offers their place as AppKit's empty guide does: a single tab held above the list's top (past the window's leading
  edge too) shows "Drag to add Favorites" under the header, the list moving down for it; carried into it the grid
  opens with the tab's tile, and let go there the tab lands as the first Favorite (`favorites-guide` 1.2 %,
  `favorites-guide-dropped`, `favorites-first`, `-dropped` 0.2 %, pointer, 2026-12-10). A single held tab shows its
  page while it is over the sidebar and, past it, the page shown before, as AppKit's `showPageUnderDrag` does, so a
  tab held over the page offers the half it would take beside that page without Option (`drag-page-split` 1.6 %,
  `-dropped` 0.4 %); GPUI had kept the held tab's own page, which the guide step showed as Violet against Green.
- Pinned section header with disclosure chevron (spring 0.3 s / 0.6), collapse and expand animation (0.12 s).
  GPUI: a press on the Space's title row hides its pinned rows (the divider stays) and shows them again, the rows
  moving and fading as AppKit's (`pinned-collapse` and `pinned-expand`, 0.2–0.3 %); over it the pointer shows the
  chevron turning with the section.
- Folder menu: GPUI shows AppKit's item for item (`folder-menu`): New Nested Folder…, Turn into Space (a new
  Space with the folder's name, icon and pinned rows, `folder-into-space`), Copy All Links (with Option held, Copy All
  Links as Markdown: a Markdown list of `[title](url)` lines, the core's `markdown_link_list`; an alternate item in
  both, `NSMenuItem.isAlternate` on the Mac, the shell's menus on Windows and Linux showing it while Alt is down),
  Change Icon… (and No
  Icon), Rename…, Duplicate, Move to, Delete and Share Folder… (see **Sharing** below) work. The Space menu's Export into
  Folder works too (the Space becomes a closed folder atop the other Space's pinned rows).
- Folders: icon with swinging panels (0.25 s), collapse 0.2 s / expand 0.25 s row motion, folder preview on hover
  (0.5 s, `BrowserFolderPreview`), rename, New Folder, nesting. GPUI: a press on a folder's row closes or opens it,
  its icon swinging (0.25 s) and, for 0.3 s after, the rows below moving on AppKit's curves for it (0.2 s closing,
  0.25 s opening) rather than the list's 0.12 s (`folder-collapse`, `folder-expand` 0.2 %; the fixture's folder is
  empty, so its steps show the icon only); rename, New Folder, New Nested Folder… and nesting as in the folder menu
  above.
  Link previews (`ui/window/folder_preview.rs`): resting on a closed folder for 0.5 s lists its tabs, each with when
  it was last used, beside the sidebar on the page's side, and on a pinned tab or Favorite of linear.app, Notion or
  Figma the latest pages visited there; the search field takes the keys, Up/Down pick, Return or a click opens,
  Escape closes, and leaving with nothing typed closes it after 0.25 s. Settings' Folder and Recent Pages previews
  switch them off. With Mail previews on, a pinned Gmail tab or Favorite lists its unread mail instead
  (`ui/window/mail.rs`: Gmail's Atom feed read with the window profile's cookies, which a blank hidden page reports
  through DevTools, at most once a minute, parsed by the core's `mail_feed`), or Checking your mail…, Sign in to
  Gmail… or No unread mail, and its row shows the red dot while mail is unread. The Mac app's Chrome engine said
  Sign in for every account (its request went through CEF, which a Chrome page has none of); it now sends the
  profile's cookies too. Checked by unit tests only (the cookie header, the core's feed reading): no Gmail account
  may sign in here, so no parity step yet. Step `folder-preview` 11.3 % (pointer, after `import-sidebar`, on the
  imported folder Papers): the card matches, its rows with their pages' icons (here the site's, which the profile
  recorded); the rest is the screen around each copy's window, which the welcome's relaunch leaves at different
  places.
- Clear: GPUI shows it at the divider's end while the pointer is over the sidebar, the line stopping short of it
  (`clear-shown`, 0.6 %); the first press archives the other tabs and keeps the one shown, an arrow then drops in
  before the word, and the second press archives that one too.
- Today groups and their headers (`BrowserSidebarTodayGroupHeader`); Clear with its two steps, divider and fade
  (0.1 s; hover text 0.12 s); Tidy Tabs. GPUI: Today folders and headings from the core's `today_groups`
  (`session/today.rs`), kept where the Mac app keeps them (its defaults key on the Mac, so both interfaces share
  them; a file beside the session elsewhere): New Folder on a Today tab makes a folder in Today and renames it
  (`today-folder`, `today-folder-named` 0.2 %), its tabs indented, a closed one showing only the shown tab; Move to
  Folder, Remove from Folder or Group, the folder's menu (Rename…, Remove Folder, Archive Tabs in Folder) and the
  heading's (Ungroup, Archive Tabs in Group); groups follow closes and drags; headings Tidy Tabs left
  (`today-headings` 0.2 %, the run seeding both copies with the same groups). Tidy Tabs itself is Max's
  (**Max** under Page tools): Tidy beside Clear and its wave, headings by the model of the Mac. Tabs ▸ New Folder… and the Space menu's New Folder make an empty pinned folder
  and rename it, as the Mac app does (`new-folder`, `new-folder-named` 0.2 %).

### Drag and drop

- One gesture owner with a semantic tree (`BrowserSidebarDragState`, [sidebar-drag-and-drop.md](sidebar-drag-and-drop.md)):
  the drag preview keeps its look, insertion indicator, folder drop band, rows placed by a drag (0.12 s), drop
  landing and cancellation (0.12 s), drops into folders, Favorites, pinned and other Spaces, between windows,
  dragging links and files in. GPUI (`window/sidebar_drop.rs`, the slots of `BrowserSidebarDragGeometry` from the
  rows the list laid out): a row's upper half puts the tab before it and its lower half after it, the insertion line
  with its hollow ring in the gap (2 pt, the ring 6 pt in the row's margin); a folder's row but for its top 8 pt takes
  it in at the folder's top, the row lit as the shown one and the band behind it; the gap after a folder lies under
  its open rows; a row without a drop (the divider, New Tab, Today's headings) reaches the nearest gap within 0.62 of
  a row. A Space's title takes it first among its pinned rows, lit; the Favorites take it before a tile or last; a
  dock icon shows its hover, shows its Space after 0.1 s and takes the tab to the top of its section there, as Move
  to does. Starting a drag shows the tab; the preview is the row's icon and title on the window's color at 0.7 with
  AppKit's outline and shadow, held where it was taken. A tab that changes section takes the page it comes back to
  from the core (`core_pinned_url_after_move`, which the shell's drops skipped before). Steps `drag-to-pinned` 1.0 %
  (held: the line over the pinned row, the preview in place) and `-dropped` 0.2 %, `drag-into-folder` 1.0 % and
  `-dropped` 0.2 % (pointer). Also (`window/sidebar_drag.rs`): near the list's top or bottom edge it scrolls, up to 480
  pt a second deeper into the edge's 32 pt; resting in the sidebar's side margin beside the rows switches to the Space
  on that side after 0.5 s, and on every 0.9 s; resting 0.5 s on the middle half of another tab's row offers a Split
  View, the half it will take lit, and the drop makes it; Option held at the drop leaves a copy at the line; files
  dragged in from other apps find the line and open there as background tabs, and so do links dragged from pages and
  other apps (the window takes web addresses and text too, `patches/0019-macos-link-drags.patch`; which addresses
  count is the core's `sidebar_drop::link_drop_urls`, as AppKit's `BrowserSidebarLinkDrop`); a dropped address loads
  at once, hidden, so its row has its page's title and icon as AppKit's does (`drop-url-sidebar`: an address dragged
  from another app onto a row's top edge opens before it in both; let go over the page, `drop-url-page`, neither
  takes it). While the pointer is over
  the sidebar the preview is cut by its edges, as AppKit's preview is a view in the sidebar; a tab let go in the list
  travels from the preview's place to its row on the landing's curve (0.12 s), the row hidden in its final place
  until it arrives. Steps (pointer, run by name): `drag-split` 1.0 % and `-dropped` 0.5 %, `drag-margin-space` 0.9 %
  (both on the next Space; GPUI's preview no longer floats over the page; the rest was the row's tooltip AppKit
  showed there during the drag, which a drag now suppresses in AppKit too, checked by a unit test, the step not run
  again against a rebuilt copy) and `-dropped` 0.1 %, `drag-copy` 1.3 % and `-dropped` 0.6 %, `link-dragged-in` 1.0 % (the page's
  link carried into the sidebar opens there in both). `drag-to-pinned` records the drop (`record_release`): the
  landing ends 100 ms after the release in AppKit and 117 ms in GPUI. Autoscroll and files are unit-tested only (the
  fixture's list does not scroll; no file drag from another app in the run). Tabs picked together
  (`window/sidebar_pick.rs`, the rules in the core's `sidebar_selection`, which the AppKit sidebar reads too):
  Command-click adds a tab or takes it out (the first one picks the tab shown too), Shift-click adds the rows from the
  anchor in the order the list shows them (not a closed folder's tabs or a closed pinned section's), a plain click
  starts over; picked rows take the selection's fill at 0.82. A drag from a picked row carries them all, wherever a
  tab goes: the list (one plan of the core, so they land side by side in their order), a Space's title, its icon,
  another window or a new one; with Option they are copied; no Split View. ⌘W archives them (one Undo), New Folder
  gathers them with the shown and the clicked tab. AppKit showed a pressed row's tab at once, which started the pick
  over, so its drag carried one tab; a picked row now waits for the release (unit test). As in AppKit, folders are
  not picked and the preview shows the held row alone. Steps (pointer, run by name): `pick-command` 0.2 %,
  `pick-shift` 0.2 %, `pick-drag` 1.0 % (held, the four picked rows in place, the preview over the pinned rows) and
  `-dropped` 0.2 % (all four pinned, in their order), `pick-archive-picked` 0.2 % and `pick-archive` 0.2 % (both
  gone). A tab let go into a closed folder lands on the nearest folder row that shows, one in a closed pinned
  section on the Space's title, fading as AppKit's `restingFrame(for:)` lands it. A single dragged tab is shown from
  the drag's start, so a closed folder shows it under its row and it lands on that row in both (`landing-folder`
  0.5 %, `-dropped` 0.8 %); the fade onto the folder's row is for picked tabs and copies, unchecked live. A landing
  now outlives the drag it ends (the list's reset took it before it drew). The folder's icon opens while a tab over
  its row would go in and lies flat again on the drop; a closed folder with the tab on screen under it shows three
  dots on its front (`showsOpenTabs`). As AppKit's rows track nothing during a dragging session, a drag keeps the
  hover it started with (the carried row shows its close button) and after the drop no row shows the hover, nor opens
  a folder preview, until the pointer moves. Between windows see Several windows above.

### Spaces

- The pager: horizontal slide on a critically damped 0.2 s spring, two-finger swipes that follow the fingers at
  half the delta and settle with velocity (`BrowserSpacePagerScrollNSView`). GPUI: a trackpad gesture over the pages
  takes its axis from its first moving point, leaning sideways; the pages follow at half the fingers' distance with
  AppKit's rubber band past the ends; a quick swipe (under 0.5 s) turns the page, a slow one has to pass the middle,
  and the pages go on from where the fingers left them; on the first Space a swipe right pulls the Library in over
  the sidebar, which fades in its place (opacity 1 − 2 × progress; AppKit also shrinks it to 0.95, which GPUI,
  without a transform for elements, does not), while the page moves away: beside the Library, or off the window's
  far edge at its size when Spaces leave it under 320 pt (`library-swipe-open`, `library-swipe-close`: `ax swipe`
  without `hid` posts the gesture to the copy for its window, by the window's number and the place in it, so these
  play in the background)
  (`swipe-next` 0.1 %, `swipe-back` 0.8 %: `ax swipe … hid` posts a phased trackpad gesture through the system's event
  stream, so they are pointer steps; after `swipe-back` the pointer rests on a row, which GPUI shows hovered and
  AppKit does not until the pointer moves). Past the last Space the page gives way against a softer band (limit
  110 pt) and the circle with a plus sits in the gap, its ring filling over 150 swipe points; full, it fills and pops
  with the trackpad's level-change tap (`browser.settings.hapticFeedbackEnabled`), and letting go slides on to the new
  Space's page; a swipe back from there returns to the last Space (`swipe-new-space` 0.4 %, `swipe-new-space-back`
  0.1 %). GPUI does not tell a gesture's momentum from a wheel, so the pager takes only
  gestures that begin over it.
- A Space's list of tabs scrolls up and down to its last row and no further, and rows that fit do not scroll at all;
  past either end the rows follow the fingers held back by a rubber band and spring back once they let go, and a
  fling that reaches an end runs past it and comes back (`window/scroll_gestures.rs`, `ElasticScroll`, under the
  list, so the pager still takes sideways gestures). Measured against AppKit's list with the same phased gestures
  at 120 fps: a 300 pt pull shows 26 pt past the edge in both, a 900 pt one 58 pt, back in about 0.25 s; a fling's
  overshoot peaks at 34 pt in both and settles over 0.45 s, GPUI's peak about 0.1 s later. The layer that moves the
  window from the list's empty places now spans the rows, at least the list's height; it followed the scroll offset
  before, which let the list grow by a screen at every scroll.
- Space header row and its menu (GPUI: the menu item for item, `space-menu`: Change Space Icon… with the picker, New
  Folder, Rename Space…, Edit Theme Color…, Hide Space Header (or Show; every Space's title row goes, the pinned
  rows moving up and folded ones opening, the row coming back while a Space is renamed; a right click on a Space's
  empty list opens its menu in both, `browser.settings.showsSpaceHeader`, `space-header-hidden`, by name), Export
  into Folder, Manage Spaces… (the Library on Spaces,
  `manage-spaces` 0.8 %), Reset all tabs in this Space (its pinned tabs back to their pages, the shown one loading
  it and the others unloading, `space-reset` 0.1 %) and Delete Space work. Delete Space and a folder's Delete ask
  first when they close tabs ("Delete “Work”?", a red Delete), then keep the Space or folder with its tabs as one
  Archive entry in the write that removes them (`core_tab_archive_group_entry`); Undo ("Undo Delete Space") and the
  entry's Restore bring it back with its folders and tabs in order under new ids (`core_tab_archive_group_restore`),
  a Space at its place among the Spaces, and the entry goes (`BrowserContainerDeletion`, the shell's
  `request_delete_container`). Set Profile (and Spaces ▸ Change Profile)
  lists the engine's profiles (`profiles.rs`, the core's `CoreProfileStore` over the user data folder), the Space's
  checked, and New Profile… makes one named after the Space and moves it there at once; a choice asks first on the AppKit sheet with its Don't ask again (`browser.settings.confirmsProfileMoves`),
  then the Space's pages close and load again with that profile's data, Favorites staying in the window's, as the
  Mac app's `setProfile` (checked live with a second profile: its folder gets the page's data). The Chrome engine
  takes the profile on macOS; on Windows and Linux its embedding API has no profile per page yet, so the pages
  stay in the window's. Live Folders ▸ GitHub makes a folder named GitHub that the window fills with the person's open pull requests, as
  the Mac app's `BrowserGitHubLiveFolderFetcher`: GitHub's pull requests page opens hidden in the window's profile
  and is asked once a second (the same expression, through the Chrome engine's `evaluate` on macOS); the folder then
  lists exactly those pages, a shown one that left staying until let go; signed out, the first round opens GitHub's
  sign-in page, and coming back to the window looks again after 5 minutes. The folders are the Mac app's setting
  (`gitHubLiveFolderIDs`). Checked live signed out (the sign-in page opens); the signed-in list is covered by
  `session/live.rs` tests. Share Space… shares it (see **Sharing** below; `space-menu` and `library-space-menu` 0.0 %, `folder-menu` 0.0 %); a Library card's menu leaves out New Folder, Live Folders and Manage Spaces…, as AppKit's); the Space dock in the footer with icons, press and hover (0.13 s /
  0.25 s); Space creation (`BrowserSpaceCreationView`), icons (`BrowserSpaceIconCatalog`), profiles per Space. GPUI:
  the dock's buttons show each Space's icon (a dot for a Space without one), with AppKit's press and hover curves and
  their tooltips (`space-tooltip`), and switch Spaces. The + over the dock opens the floating menu (`window/create.rs`,
  `ui/floating_menu.rs`) where AppKit's opens, its tail on the button and its plus turned into a cross (`create-menu`
  6.0 %: New Boost opens the Boost editor on a website; New Easel and New Note make one; New Split is Add Split
  View; 6.9 % in a whole run: AppKit's card capture takes in the window under the card's transparent corners, there a
  selected row and the mini player, where GPUI's panel is a window of its own and its capture shows none of it). New Space (that
  menu and Spaces ▸ New Space…) slides in the page after the last Space with the Favorites and the address row
  hidden at once and the pages' top following on the rows' curve (0.12 s), and back: the picture the system draws, the name with its icon (the icon picker), Profile, Choose a Theme (the
  theme editor), Create Space and Cancel (`new-space` 0.4 %, `new-space-named` 0.3 %, `new-space-created` 0.1 %;
  0.4 %, 0.4 % and 0.1 % in a whole run, with the mini player over the footer and the page ending above it). The
  window shows the new Space's theme while the page is up, none until one is chosen.
  Its Profile pop-up lists the engine's profiles, the chosen one checked, then New Profile; Create Space gives the
  Space that profile, or a new one named after it, as the Mac app's `commitCreatingSpace` (hidden without profiles,
  as AppKit's).
- Theme editor (`BrowserSpaceThemeEditor`). GPUI: `ui/theme_editor.rs`, from the Space menu and Spaces ▸ Edit Theme…:
  the pad with its dot grid and knobs (the key one grows under the pointer, knobs glide 0.25 s to a chosen swatch or
  a press away from them), the backing, add and remove buttons, five pages of swatches sliding 0.25 s, the wave
  slider drifting while in use, the texture dial (a click on its center adds texture, then cycles it), ⌘Z through
  30 edits; each change applies to the window at once and the end of a gesture saves. The popover's window is
  borderless with the system's shadow and NSPopover's dark material behind the card (`oa_native_popover_material`,
  without an arrow, as AppKit's popover hides its anchor), its card 14 pt past the sidebar and centered on the
  Space's title, kept on screen (`theme-editor` 0.6 % on a 2x display, 1.2 % on a 1x one: there the pad's 1 pt dots
  at a half point fall between two pixels, which AppKit's oval shares and GPUI's whole-pixel quads did not, so each
  is drawn as a quad on either pixel with its share; `theme-swatch` 0.3 % and its window 0.1 %). Dragging on the pad, the slider and the
  dial was checked live with the real pointer on an idle Mac (the key color lands where the drag ends, the window
  takes it), and their geometry by unit tests; it has no parity step yet, as cua-driver refuses background input to
  a GPUI popover.
- **Sharing** (`share.rs`, `ui/window/share.rs`, as `BrowserShareFlowController`): Share Space… and Share Folder…
  (Space header, Library card and folder menus) ask signed out to open Settings; signed in they read the account's
  links for when this Space or folder was shared before, ask with what the link shows, publish its pinned tabs and
  folders with their icons (32 px PNGs) and the Space's colors and symbol (`/v1/shares`; the core's `share` makes the
  list), copy the link and offer Open Link. A shared page's Add to OpenArc link (`openarc://share/<id>`) reaches the
  shell through the Chrome engine's hand-over (the core keeps it from becoming `chrome://share`, in both interfaces)
  and asks to add the Space (after the others, then shown; one already here says so) or the folder (at the top of
  the shown Space). Accounts lists the links with kind, tabs and date, Copy Link and Stop Sharing. An Easel's Share
  View-Only Link… and a Boost's Share Boost… (the editor's title menu, the Library row's menu) publish the request
  the core writes (`easels::share`, pictures over 1.5 MiB sent as smaller JPEGs; `core_boost_share_request`) after
  the same questions; a server from before these kinds answers 400 on `kind`, which says "Sharing Easels isn't
  available yet". An Easel's link opens its page in a tab; a Boost's asks to add it, and one with JavaScript asks
  Add Without JavaScript, Cancel or Add with JavaScript, as the Mac app does. The Boost editor's title menu also has
  Shuffle (the core's `boost_shuffled`: a random tint and another font, one undo step; control file
  `boost-shuffle`). Step `share`
  (pointer: both copies on one throwaway account of `parity/sync_server.sh`, sync paused; each copy's link read from
  its own pasteboard, each adding the folder from its own link): the questions and alerts match word for word
  (`share-space-confirm` 0.04 %, `share-space-copied` 6.4 %, `share-folder-copied` 7.6 %, `share-add` 7.4 %:
  AppKit's flow makes the window key before its sheet, so its default button shows blue where the background GPUI
  copy's stays gray; `share-folder-confirm` 49 % crops the GPUI sheet short), Accounts' links 6.3 % (the GPUI copy,
  reading the list after both shared, also lists the AppKit copy's folder), the window with the added folder at the
  top of the Space 3.1 % (2026-12-08). The copies keep their account session in a file of the run's
  (`OPENARC_PARITY_ACCOUNT_DIR`, `~/Library/Application Support/OpenArc/Account-<suffix>`, cleared with the profile),
  never in the person's keychain: an item an older build of a copy made could not be deleted by the next one, which
  then signed in again at launch. The account steps also sign out a session still shown when they open Accounts and
  start that copy from the fixture again. A session the server refuses (401) only goes to the log in both
  interfaces: the switch stays on at "Syncing…" and sharing says to sign in again (`sync_status` test). A tab opened
  at the link (by a page's link, the agent or the command bar) shows about:blank once the engine hands the link over,
  as AppKit's (unit test). On Windows and Linux the engine's table asks the shell before every frame's navigation and
  redirect (`hands_over`): a sign-in's callback and the Add button go the same way, and an app's link (a scheme the
  browser doesn't load) opens its app through the system (`app_links.rs`: `AssocQueryString` and `ShellExecute`,
  `xdg-mime` and `xdg-open`, at most one a second per page) instead of reaching Chrome's protocol dialog in its hidden
  window; a Shift-clicked link opens Peek (`opens_elsewhere`). Steps `handover-sign-in`, `handover-app-link`. Their
  alerts are the shell's dialogs (`ui/dialogs.rs`), in a pop-up window over the browser window.

### Command bar

- The standard command bar is up to 763 pt wide and centers on the whole window for ⌘T, New Tab, ⌘L, and Add Split View.
  Clicking an address opens a compact editor at its position. The sidebar editor grows inward from either edge up to half the window width. The toolbar editor matches the address field width.
  In GPUI (`ui/command_bar.rs`), the panel has an opaque tint, a border and AppKit's shadow
  (38 % black, 40 pt, 18 pt down); shown and hidden at once. AppKit's panel puts a HUD material under the same
  opaque tint, which hides it, and dims no page, so neither does the shell: `command-bar` 0.9 %, `command-bar-typed`
  0.8 %, `command-bar-pages` 1.0 %, `command-bar-next-group` 1.0 %, `command-bar-previous-group` 1.2 %,
  `command-bar-commands` 0.9 % (2026-12-08).
- Suggestions with nothing typed (open tabs, Switch to Tab with the arrow button), history, bookmarks, commands,
  site search (`browser.command.site-search`), answers (`BrowserCommandBarAnswerView`), selection scroll (0.05 s), icons per row. GPUI: typed text lists its own page or search, open tabs (a tab
  of another Space names that Space where others say Switch to Tab), notes, the phones' tabs, then bookmarks and
  visited pages (`crate::bookmarks`, the core's `bookmarks_matching` and `CoreHistoryStore::suggestions` without the
  search engine's results pages), each "title — address" with its page's icon, up to the core's count of pages
  (`command-bar-pages` 1.1 %). Command-Down and Command-Up move to the next or previous group, pages, searches and
  commands (`command_bar_group_target` in the core, which the Mac app calls too; `command-bar-next-group` 1.1 %,
  `command-bar-previous-group` 1.3 %). The magnifier opens the search engines, the current one checked, and the
  latest eight searches (`CoreHistoryStore::recent_searches`, none in an incognito window); an engine chosen
  searches the typed text there from now on, a search chosen is searched again (`command-bar-search-menu`, pointer:
  the same items). The app's commands follow the pages and searches for typed text, six at most and before the
  plugins' (`menu_commands/command_rows.rs`): the commands of Settings ▸ Shortcuts the shell does and the window can
  do now, found by their titles, help titles, IDs, other words and shortcut as `commandActionSuggestions` finds them
  (the words and symbols are written into `shortcut_catalog.rs` by `shortcut_catalog.py`, the matching and the
  shortcut's words are the core's `command_bar::matching_commands` and `shortcut_search_aliases`), each on a tile with
  its symbol and its shortcut on a badge, white on the selected row; a switch names what it does next (Pin Tab, Hide
  Bookmarks Bar); choosing one does it as its menu item does. `command-bar-commands` 0.9 % ("new no": New Note with
  ⌃⇧N). After the commands and plugins' commands, up to six actions in all, come the new documents and the internal
  pages the text names (`command_rows::document_and_page_rows`: the core's `new_documents_matching` and
  `internal_pages`, found as commands are), an internal page with its address after its name: "passwords" lists Open
  Passwords — openarc://password-manager/passwords in both (`command-bar-internal` 0.9 %). Up and Down stop at the
  list's ends (the shell's went round), Command-Down counts these actions with the commands and Ask with the
  searches, and the list scrolls the least that shows the selected row (`command-bar-internal-up` 0.9 %,
  `command-bar-internal-last` 1.4 %, Open Passwords scrolled into view in both). The
  magnifier shows its tooltip, "Search Engine and Recent Searches": the system's on the Mac, as AppKit's `toolTip`
  (`openarc_native::commands::set_tool_tips`; `command-bar-search-tooltip` 2.0 %, pointer), the window's own bubble
  elsewhere.
- Instant answers (`BrowserInstantAnswerCardView`). GPUI: the same card above the list (`command_bar.rs`), 66 pt
  under an 8 pt gap, its tile colored by kind, the answer, what it answers, the source and copy or open. Sums and
  unit conversions come from the core as they are typed; rates (open.er-api.com), weather (Open-Meteo), flights
  (adsbdb) and encyclopedia entries (Wikipedia, with its picture cut square) once typing pauses 250 ms
  (`instant_answers.rs`); the core reads the services' answers and the Mac's locale writes the numbers and amounts
  (`openarc-native` `page_tools`). A click copies a sum, saying Copied for 1.5 s, or opens the answer's page
  (`answer-sum` 0.6 %, `answer-conversion` 1.0 %). Network answers need `openarc_native::fetch`, which is the Mac's
  only for now. Both interfaces make the card a stop of the arrow keys: Up from the top row (or Up or Down with no
  rows) selects it with the hover's fill, Down goes back to the top row, Return copies or opens it as a click does;
  new text, another kind of answer or a row clicked gives the selection back to the rows (`isInstantAnswerSelected`,
  `CommandBar::answer_selected`). Settings ▸ Search ▸ Instant Answers (on by default) turns the cards off: no card and
  no request (`instant_answers::plan`). Answers from a service come only with Search Engine Suggestions on, which in
  both interfaces asks Google alone, and in the shell now asks nothing with the switch off
  (`prefs::search_suggestions_enabled`; it used to ask on every key whatever the switch said). A page opened from the
  command bar opens at the top of Today, as AppKit's `placesAtTop` (it went to the end).

### Text fields

Every one-line field of the shell is `ui/text_input.rs` (`TextInput`): the command bar and the address it edits, the
find bar, renaming a tab, folder or Space, the small window's address and Space search, the folder preview's and the
Library's search, Settings' fields, dialogs and the plugin views. What its keys do is `ui/text_edit.rs` (`TextEdit`,
unit-tested), the commands of `NSTextView` in a field editor with AppKit's standard key bindings
(`StandardKeyBinding.dict`), checked against a field editor command by command (word stops, what each deleting key
takes, Transpose, the kill buffer, how Shift grows a selection). Keys go by the key's position under any layout:
with Command or Control GPUI reads the key's US letter when the layout's is not Latin (GPUI patch 0021), and
Delete, the arrows and Return have no letter. A key that is a menu item's shortcut in the Mac app stays the menu's,
as there (⌃D Developer Mode, ⌃⇧E New Easel, ⌃⇧N New Note). A list over a field takes Up and Down first
(`capture_action` on `MoveUp`, `MoveDown`): the command bar's rows (⌃P and ⌃N too, and ⌘↑ ⌘↓ for its groups, as
AppKit's command bar takes `moveUp:`), the folder preview's and the small window's Space picker. The note editor and
the Easel's text are editors of their own with their own keys.

| Keys (Mac) | AppKit (`NSTextView` command) | GPUI before | GPUI now |
| --- | --- | --- | --- |
| ⌫, ⇧⌫, ⌃H | `deleteBackward:` (a whole character) | ⌫ only | all three |
| ⌥⌫, ⌃⌥⌫ | `deleteWordBackward:`, to the word's start | none | same |
| ⌘⌫ | `deleteToBeginningOfLine:` | none | same |
| ⌃⌫ | `deleteBackwardByDecomposingPreviousCharacter:` | none | a combining mark goes; a precomposed letter goes whole (no Unicode decomposition in the shell) |
| ⌦ (fn-⌫), ⌃D | `deleteForward:`; ⌃D is Developer Mode's in both | ⌦ | ⌦ |
| ⌥⌦ | `deleteWordForward:`, to the word's end | none | same |
| ⌘⌦ | nothing | nothing | nothing |
| ⌃K, ⌃Y | `deleteToEndOfParagraph:` into the kill buffer (the selection, if any), `yank:` | none | same, one kill buffer for the process |
| ⌃T | `transpose:`; at the end the last two; nothing with a selection | none | same |
| ⌃O | `insertNewlineIgnoringFieldEditor:`: a line break in a plain field; the command bar opens its row | none | the command bar opens its row; a plain field takes no line break |
| ←, →, ⌃B, ⌃F | `moveLeft:`/`moveBackward:`; a selection collapses to its edge | ← → | all |
| ⌥←, ⌥→, ⌃⌥B, ⌃⌥F | `moveWordLeft:`, `moveWordRight:` (UAX #29 words; from a selection's edge) | none | same |
| ⌘←, ⌘→, ⌃A, ⌃E, ⌃←, ⌃→ | the line's start and end | ⌘← ⌘→ | all |
| ↑, ↓, ⌃P, ⌃N, ⌥↑, ⌥↓ | `moveUp:`, `moveDown:`: the field's start and end | none (the command bar's rows only) | same; lists over a field take them first |
| ⌘↑, ⌘↓ | `moveToBeginningOfDocument:`, `…End…` | none | same (the command bar's groups) |
| Home, End, Page Up, Page Down | scroll only: the caret stays | Home and End moved the caret | the caret stays |
| ⇧ with ←, →, ⌃B, ⌃F, ⌥←, ⌥→ | the selection's moving end goes; the other stays | ⇧← ⇧→ | all |
| ⇧ with ⌘←, ⌘→, ⌃A, ⌃E, ↑, ↓, ⌘↑, ⌘↓, Home, End, Page Up, Page Down | the selection grows to the line's end, keeping its far end | none | same |
| ⌘A | Select All | yes | yes |
| ⌘Z, ⇧⌘Z | Undo, Redo: typing in runs, deleting in runs, every other edit a step | none (Edit ▸ Undo unavailable) | same, 100 steps; text set from outside starts over |
| ⌘C, ⌘X, ⌘V | Copy, Cut, Paste (a line break pasted as a space) | yes | yes; Cut and Paste undo |
| ⇧⌘V | Edit ▸ Paste and Match Style | yes | yes |
| ⌥⇧⌘V | nothing (no menu item has it) | nothing | nothing |
| Double click, triple click | the word (or the space or mark) under the pointer; the line | none | same; a drag after a double click grows by words |
| Click, ⇧-click, drag | caret, extend, select | yes | yes |
| Input method | marked text underlined, committed by the input method | yes | yes (marked text goes to the input method first, so ⌘⌫ and the arrows act on it there) |
| The Russian layout | ⌘⌫ and every shortcut above by the key's position | ⌘ letters by position | all, ⌃ letters too |

| Keys (Windows, Linux) | Edit control | GPUI before | GPUI now |
| --- | --- | --- | --- |
| Backspace, Delete | a character | yes | yes |
| Ctrl+Backspace, Ctrl+Delete | to the word's start, end | none | same |
| Ctrl+←, Ctrl+→ (⇧ to select) | the word's start; the next word's start on Windows, the word's end on Linux | none | same |
| Home, End (⇧ to select) | the line's start, end | moved, no ⇧ | both |
| Ctrl+Home, Ctrl+End (⇧) | the text's start, end | none | same |
| Ctrl+A | Select All | yes | yes |
| Ctrl+Z, Ctrl+Y, Ctrl+⇧Z | Undo, Redo | none | same |
| Ctrl+C, Ctrl+X, Ctrl+V, ⇧Delete, Ctrl+Insert, ⇧Insert | Copy, Cut, Paste | Ctrl only | all |

Checked live in the background copies (`text-*` steps of `INPUT_STEPS`, the keys posted to each copy, the Russian
layout's letters on the event for `text-russian-*`): `text-*` 0.5–1.1 %, the Russian layout's ⌘⌫ 1.0 % and
⌃A (ф) 0.6 % (2026-12-12). With the Russian letters on the event AppKit's copy ignores ⌃K (л) and ⌃E (у) where the
shell takes them by the key's position (`text-russian-control-k`, `-end` 15.1 %): the Russian layout itself maps ⌃
with those keys to the Latin control characters (⌃ф gives U+0001, as ⌃A), so the shell does what the layout says.
⌃O, ⌃Y and the mouse's double and triple click are unit-tested only.

The command bar's answer: `answer-arrow-up` (Up from the top row to the Wikipedia card), `-down`, `-up-again` (⌃P)
0.9–1.0 %, `answer-arrow-opened` 0.1 % (Return opened the article in both), `answer-copy-up` 0.5 % and
`answer-copied` 0.5 % (Return on a sum copies it, Copied on the card). With the mouse (`answer-mouse-click`, real
pointer): the card shows "Click to open" (or "Click to copy") as a button's tooltip under the pointer and draws in to
0.985 while held, as AppKit's card, and the click opens the article (0.8 %, 0.1 % opened). Settings ▸ Search ▸ Instant Answers and
Search Engine Suggestions off (`answers-off-*`): no card for a sum or a name and none of the engine's suggestions,
0.2–1.0 %, the pane with both switches off 1.2 %.

### Page tools and other devices

- View's page tools (Reader … New Boost from Description…), Edit ▸ Highlight Selection (⌃⌘H), Archive ▸ Back to Search
  Results (⌥⌘S) and Recently Closed, with their keys. GPUI (`window/page_extras.rs`): Archive ▸ Recently Closed lists
  the latest twelve closed tabs from the Archive and reopens one where it was, shown; a right click on New Tab, or a
  press held half a second, shows them under their heading (`recently-closed-menu`, pointer: the same items; AppKit's
  menu ends in the separator macOS adds to a view's context menu). Notify Me… and New Boost from Description… show the
  Mac app's sheets, drawn by AppKit through `openarc-native` (`notify-me`, `describe-boost`: alike but for what Apple
  Intelligence changes, see below); the watches are the Mac app's (`browser.pageWatches`, `page_watches.rs`), checked
  every five minutes while the shell runs and told in a notification when the page's text changed. Hide Distracting
  Items starts or stops zapping for the site's Boost. Reader, Summarize, the video viewer and Dark Mode for This Site
  are the site control center's (`window/page_tools.rs`). Highlight Selection marks the selected text through the
  Mac app's page tools script, keeps it for the page's next visit (marked again as the page loads, none in an
  incognito window) and adds it to the page's note under a link to the page; the highlights are the core's
  `page_highlights`, kept where the Mac app keeps them (`browser.pageHighlights`), which the Mac app now calls too.
  Back to Search Results goes back to the latest search engine results page in the tab's history through the
  engine's DevTools (`Page.getNavigationHistory`, the core's `searched_text` telling a results page). Their notes,
  the hint as zapping starts and Capture's copied picture show at the window's corner as the Mac app's capture toast
  (`window/page_note.rs`): `highlight` 0.7 %, `highlight-nothing` 0.5 %, `back-to-search-none` 0.5 %, `hide-items`
  0.5 %, `hide-items-done` 0.2 %. The way back to a results page is checked by unit tests only, as the fixture
  pages have no search engine to come from.
- **Apple Intelligence.** FoundationModels is Swift only and the shell builds without Swift (on the Linux build
  host too), so the Mac app it runs in answers: `BrowserGPUIIntelligence.swift` (`OpenArcIntelligence` to
  Objective-C) runs the AppKit interface's own prompts and checks on the on-device model, and the shell's macOS
  layer finds it by name (`openarc_native::intelligence`, `crate::intelligence`). Requests and answers are JSON;
  summaries and answers stream. Notify Me asks the model whether a change of the page is the one waited for
  (`BrowserPageWatchChecker.verdict`) and tells any change without it; its sheet says so only then. New Boost from
  Description offers Create while the model is there: the request and the page's outline (the Mac app's script) go
  to `BrowserBoostWriter`, the sheet shows it working, and the Boost goes into the page's Boost with its editor open
  (`ai-boost-create`, a grayscale Boost written in both, 0.2 %). `notify-me` and `describe-boost` 0.0 %. Windows and
  Linux have no such model: there every task runs on the person's ChatGPT plan instead, with the same prompts and
  answers (`openarc_core::max_chatgpt`, `crate::intelligence::chatgpt`; docs/max.md), and on the Mac Settings ▸ Max ▸
  Model picks it over Apple Intelligence. On Windows and Linux the shell draws both sheets itself
  (`ui/page_sheets.rs`), in a pop-up window over the browser window in the platform's dialog look (`dialogs::Style`),
  with the Mac's fields, steps and answers: Notify Me's question, field, Frequency menu (the shell's pop-up menu),
  Time field (hours and minutes, arrows and digits as `NSDatePicker`'s), schedule line, the note without a model
  (naming ChatGPT there), Stop Notifying for a watched page, Cancel and Done (off while the field is empty); New Boost
  from Description's four kinds, each kind's three examples that fill the field, Back, the field, the status line
  and a turning ring while ChatGPT writes, Cancel and Create (off with the reason shown when signed out or in an
  incognito window). Each sheet follows its content's height. A watch's notification is the system's own there
  (`site_notifications::post_link`), its click opening the page; the page is read with WinHTTP or libcurl
  (`openarc_native::fetch_page`, which returned nothing off the Mac, so Easels' link cards and Max's link summaries
  read nothing there either before). Preferences written off the main thread (a watch's check) now reach their
  observers on the main thread there (`settings::set_main_thread_dispatch`): the download folder's observer called
  Chrome from a worker thread, which killed the process (a `CHECK` in `GetDownloadManager`). `linux_check.py` and
  `windows_check.py` `notify-me-*` (sheet, typed, saved, changed to every 6 hours, told through the stand-in's
  verdict, clicked, stopped) and `describe-boost-*` (the kinds, Improve Focus, an example, a Boost written and its
  editor open) pass.
- **Max** (`BrowserMaxCoordinator`, docs/max.md). GPUI: `ui/window/max.rs`, each feature while its switch in
  Settings ▸ Max is on, the window is not incognito and the model answers; the tasks are the Mac app's
  (`BrowserGPUIIntelligence.swift` on Apple Intelligence; on Windows and Linux, and on the Mac when Settings ▸ Max ▸
  Model says ChatGPT, the same prompts on the lightest model of the person's ChatGPT plan at low reasoning, through the
  chat's sign-in; Settings ▸ Max offers Sign in with OpenAI until then). `linux_check.py` and `windows_check.py` play
  `max-signed-in`, `max-tidy-tabs` (six fixture pages under the stand-in's two headings, on `gpt-6-luna`) and
  `max-summary` (Summarize streams into Reader) against `chat_stub.py`. Tidy Tabs: Tidy (brush, "Tidy") before
  Clear with a bar between them while the pointer is over the sidebar and Today has six tabs, fading in and out where
  it stands beside Clear (it moves aside only while shown, as Clear comes or goes; both interfaces), and the divider's line
  as a sine wave sliding a period every 0.45 s while the model sorts; the headings go under the tabs it leaves, in one
  Undo step, folders left alone (`apply_tidy_groups`, the core's `groups_tidied` and `groups_regrouped`); Tidy Today
  Tabs in the command bar and Settings ▸ Shortcuts. Grouping without a click is gone from both interfaces. Tidy Tab
  Titles: a tab the person moves from Today to the pinned tabs or the Favorites gets the model's shorter title as a
  rename (Undo), its row sweeping once and saying "Double-click to rename" for 3 s; another window's or device's
  changes are left alone. Tidy Downloads: a finished download is renamed on disk (" (1)" for a taken name), the
  card above the sidebar's footer for 8 s, held while the pointer is on it, Undo and Close. 5-Second Previews: the
  Chrome engine reports the link under the pointer (`PageEvent::StatusChanged`, the shim's `didChangeStatus`); Shift
  held 0.3 s, or a rest of 0.5 s on search results, shows the card by the pointer with the site, the title (read off
  the fetched page at once), the main point and the facts, loading bars pulsing meanwhile; the page is fetched
  without cookies (`openarc_native::fetch_page`), the last 40 summaries kept; a written summary's share button opens
  Copy Summary (the core's `link_summary_share_text`) and Copy as Image (the card drawn off screen,
  `render_element_to_image`, as AppKit's `picturePNG` caches its view); a key, a scroll, a click elsewhere or
  Escape closes it, as an app-wide event monitor sees them over the page (`openarc_native::intelligence::watch_input`,
  which also follows Shift). Ask on Page: Find's text with three words or a question mark offers "Ask about this
  page" with ⌘↩ under the bar; ⌘↩, or Return without a match, reads the page's text and streams the answer into a
  card there. Instant Links: Shift-Return on a search opens a blank tab at the top of Today at once, each search the
  model plans in a tab below it, each going to its first results (the core's `instant_links` script), then side by
  side or in a Today folder when asked; Back stays off on a tab whose only earlier page is the blank one (the Chrome
  shim's `reportLoading`, as the Mac app's `PeerPageCanGoBack`). Steps (`max-*`, background, behind a proxy that
  answers nothing; the model words each copy's answers afresh, so Today's headings differ by copy; both copies play
  each step at once, as one after the other the first one ran ahead: its Tidy Downloads card gone before the capture
  and Undo, its preview loaded, its Tidy Tabs done, the agent's pill left in the second one only): `max-tidy-wave`
  0.6 %, `max-tidy-done` 1.7 %, `max-pin-title` 0.9 %, `max-pin-title-done` 0.8 %, `max-ask-row` 1.1 %,
  `max-ask-answer` 1.2 %, `max-ask-closed` 0.8 %, `max-preview-loading` 1.4 %, `max-preview` 1.6 %,
  `max-preview-closed` 0.9 %, `max-download` 0.1 % (the AppKit copy showed the engine's own download bubble over
  the address field, hanging from the toolbar of the engine's hidden window; the rebuilt engine shows none,
  `download-bubble.patch`, see [chrome-engine.md](chrome-engine.md); 2026-12-08), `max-download-undo` 0.8 % (Undo pressed through accessibility
  takes the name back in both), `max-instant-blank` 1.4 %, `max-instant` 1.4 % (2026-12-08). Left: no beep when Tidy
  Tabs finds nothing to group (the checks play no sound).
- Handoff. GPUI: the window offers its shown web page as an `NSUserActivityTypeBrowsingWeb` activity, current while
  the window is key, and a page handed over from another device opens in a new tab (the app delegate, GPUI's or the
  Chrome engine's, learns `application:continueUserActivity:restorationHandler:`).
  The Mac app's `BrowserAppIntents.swift` supplies Siri and Shortcuts for both interfaces. GPUI offers loaded
  HTTP(S) pages from profile windows and names the tab in Handoff where supported. Reader supplies the page text.
  Open Page uses link rules.
- AppleScript. GPUI uses the app's `OpenArc.sdef` and `BrowserScripting.swift` through `BrowserGPUIAutomation.swift`
  and `ui/window/automation.rs`. Cocoa Scripting handles windows, Spaces, and tabs. JavaScript requires Allow
  JavaScript from Apple Events.
- **Links from other apps** (`application:openURLs:` and `openAboutLink` in the Mac app's app controller). GPUI: the
  app delegate (GPUI's or the Chrome engine's) hands web pages, files and OpenArc's own links to the shell
  (`oa_page_tools_handle_links`), which opens them as the Mac app does (`open_link_from_elsewhere`,
  `window/page_extras.rs`): a shared Space's link adds it, a plugin's `link.opening` may drop a web link or send it
  elsewhere, the first link rule sends it to its Space or the small window, a Google Meet link opens in the front
  window's shown Space as the Mac app's does (`open_meet_link`: its tab of the meeting, else its Meet tab in no call,
  else a new tab), Settings' small window for links from other apps (on by default) takes web links, and anything else opens as a new tab of the front window, which
  comes forward unless the app started with `--no-activate`. Handoff and Notify Me's notifications take the same
  way. Steps `link-small-window` 0.2 % and `link-new-tab` 0.2 % (each in a run of its own: `open -g -a` with each
  copy, the setting written before launch). A link that starts the app opens too: the shell takes `GetURL` and
  `OpenDocuments` Apple events from `applicationWillFinishLaunching` on (before GPUI's delegate, and on the Chrome
  engine before any delegate) and keeps links until its first window opens them (`page_tools::capture_launch_links`;
  `link-starts-app` 0.3 %, both copies quit and started with the link, 2026-12-10; it was lost before).
  Files opened from Finder or the Dock use the same new-tab path. Both Mac interfaces register HTML and XHTML as
  web pages and OpenArc as an alternate PDF viewer. Make Default requests saved pages without changing the PDF
  viewer. Linux desktop entries also offer PDF under Open With. Untitled file tabs show the decoded filename and
  keep the full URL in the address bar. Windows handles file arguments on the first launch, including paths handed
  through the Chrome engine. Forwarding from a second Windows launch is still missing.
- **Sites that open links** (`BrowserProtocolHandlers` and the core `protocol_handlers`). A page can ask to open links
  with `navigator.registerProtocolHandler`, and the front window asks for permission. Settings ▸ Links lists sites
  with Remove. Email Links is off by default. Enabling it requests the `mailto` association on macOS, puts OpenArc
  first in the user’s `mimeapps.list` on Linux, and adds `mailto` to the installed app’s `URLAssociations` and opens
  Default apps on Windows. Turning it off on macOS returns the association to Mail if OpenArc still owns it. Chrome
  and AppKit WebKit inject the script at document start, and registration requests pass through
  `openarc://protocol-handler`. Ladybird handles only `openarc-auth` in its Mac external URL callback, so do not
  assume other schemes work there.
- Dragging the address out of the address row (`BrowserPageLinkDrag`). GPUI: past 4 pt the window starts an AppKit
  dragging session with the page's link, title and recorded icon in the same capsule; a click still opens the
  command bar.
- Agents (`openarc` CLI and MCP, [agent-access.md](agent-access.md)). GPUI (`src/agent/`, core `agent::sessions`):
  the shell serves the same socket and protocol while agent access is on, through the engine's DevTools: status,
  tabs, profiles, open, select, here, close, navigate, back, forward, reload, read, snapshot (refs, `--diff`), click,
  dblclick, fill, type, press, scroll, hover, choose, check, uncheck, screenshot, pdf, viewport, eval, wait, dialog,
  spaces, space new, select and update, pin, batch, each agent session's own background tabs, and the changes report.
  The first request of a program asks the person in the same alert (Allow, Allow Once, Don't Allow), remembered in
  the same defaults; while an agent acts, the window shows the pill naming it with the app's icon and Stop, which
  turns agent access off. A socket another app already answers on is left to it. Steps `agent-consent` 0.0 %,
  `agent-presence` 0.5 %, `agent-presence-gone` 0.4 %, through each copy's own `openarc` on its own socket. Also
  served, each answer checked alike against the AppKit copy's through the copies' own `openarc`: history, notes,
  note, downloads, download (the tab's cookies and referrer reach the server), logins, signin (the same alert; the
  password lands in the page and `eval` is refused after), `scripts list|install|test|uninstall`, `themes
  list|use` and `plugins list|enable|disable|run` (`crate::plugins`, below), and (`agent/service/browser.rs`)
  `bookmarks` with their folders, `split`, `commandbar` with its rows, `commands` and `command` (the shell's actions
  for the commands it does: `ui/shortcut_overrides.rs`), and `upload` into the field, its label or the field a
  click opens, through DevTools' `DOM.setFileInputFiles` (steps `agent-bookmarks`, `agent-bookmarks-query`,
  `agent-commands` alike, `agent-commandbar` 1.0 %, `agent-split` 0.6 %, `agent-command` 0.0 %, `agent-upload` and
  `agent-upload-label` 0.5 %, the chosen files named on the page). `commands` and `command` answer as the window's
  state allows each command, by the Mac app's `isCommandBarActionAvailable` rules (`command_rows::can_do_command`,
  which the command bar's rows use too): Stop Loading while a page loads, Go Forward with a page ahead, Reset Tab away
  from its pinned page, Collapse and Expand All Folders, the zoom limits, Jump to Selection off. ⌘1 to ⌘8 show the
  sidebar's tab at that place and ⌘9 the last, a Split View counted once, as the Mac app's hidden Tabs items do.
  `agent-commands` and `agent-commands-loading` (slow.html held for 20 s) list the same availability in both,
  Stop Loading on only while loading (2026-12-10); a bookmark's `commandbar` row says `bookmark`. The commands the
  shell lacked do as the Mac app's (`window/list_commands.rs`): Translate Page (a web page: the Chrome engine's own
  translation to the system's language, `oa_chrome_page_translate`, again reverting it; tried twice for 15 s, then
  the page opens in Google Translate, as other engines do at once), Mute All Tabs and Unmute All Tabs (offered while
  a tab sounds or is muted), Show iPhone Tabs (the Library's Mobile section) and Add Split View to Top, Bottom, Left
  or Right (the command bar's empty pane on that side of the shown page, the page chosen going there). Steps
  `list-commands` and `list-mute-all-state` offer the same in both; `list-mute-all` 0.2 %, `list-unmute-all` 0.2 %,
  `list-mobile-tabs` 0.4 %, `list-translate` 0.4 % (german.html in English in both), `list-left-split` 0.9 % (the empty pane
  and the command bar over it on the left in both), `list-left-split-open` 0.4 % (2026-12-10).
- Plugins (`BrowserPlugins`, `BrowserPluginHost`; docs/plugins.md). GPUI: `crate::plugins` reads
  `<config>/plugins`, keeps the Mac app's `plugins.json` and storage beside the profiles (Windows requires its own
  approval), shows the consent panel (`openarc_native::plugins::consent`, the AppKit panel's title, lines and
  buttons) and starts `openarc-plugin-host` from the app's `Resources/bin` through the core's sandbox with the
  channel as descriptor 3; it answers every request the core allowed: `ui.toast`, `settings.get`, `tabs.list`,
  `tabs.open`, `tabs.group` (a Today folder), `tabs.move`, tab and navigation events, storage, secrets (Keychain
  items of the copy's runtime) and `net.fetch` (a redirect off the manifest's hosts refused). `openarc plugins
  enable|disable|run` and Settings ▸ Plugins (a switch per plugin, its text and toggle settings while on)
  act on it. Checked live on an isolated copy with the smoke test's plugin: the consent panel, then `hello` twice
  (setting and stored count, the toast), the `tabs` view's tree (25 nodes), `open`, `fetch` (200 from 127.0.0.1,
  example.com refused), `arrange` (folder, moved order), a navigation event, `disable` (the host gone) and Settings'
  switch turning it off. What a plugin adds shows as in AppKit: a command's view in a utility panel per plugin and
  view, 80 pt below the front window's top (`ui/plugin_view.rs`), toasts over the window's bottom for 3 s, command
  bar rows (local actions of `command_bar_assemble`, so a command whose title starts with the text comes first, on
  its tile), toolbar buttons after the pinned extensions, tab menu items after Share (each gets the tab),
  `tab.opening` (`Session::open_tab` asks it; pages the engine opened are not asked) and plugin themes (their
  colors). Settings' switch goes by whether the plugin is on, not by what it last drew: in a window in the
  background that had not drawn the last change, a press meant to turn a plugin back on turned it off again.
  Steps (run by name; the smoke test's plugin in both copies' config folders): `plugin-consent` 0.0 %,
  `plugin-toast` 0.4 %, `plugin-command-rows` 1.1 %, `plugin-view` 4.8 % (the panel's place and size alike, glyph
  edges of its dense text), `plugin-toolbar` 4.2 % (pointer; the screen around the window), `plugin-tab-menu`
  items alike (pointer), `plugin-settings-off-on` (off, then on, in both), `plugin-theme` 3.3 % (AppKit also takes
  the theme's 40 pt rows), `plugin-off` 1.2 %. AppKit's fix from the comparison: in the background its toast showed
  nowhere and its view opened at the screen's corner, as both went to the active window; they now go over the
  frontmost browser window. `link.opening` is asked for each web link another app opens with the shell (below,
  **Links from other apps**). A plugin's theme takes its metrics, type and hidden parts as a folder's does (below,
  **Theme**). Linux now verifies a seccomp host and Windows uses a [private LPAC channel](windows-plugin-sandbox.md).
  All three platforms broker plugin HTTP requests in the browser and check the manifest on redirects.

### Over the page

- Peek and small windows handle ⇧⌘C and ⌥⇧⌘C in `page_link.rs`. Both shortcuts remove tracking parameters. Markdown
  uses the panel title. A blank panel leaves the clipboard alone. The `copy-panel-*` and `copy-small-*` steps
  compare both implementations to the expected links on separate private pasteboards.
- `window/page_note.rs` offers Undo after archiving, Go to Space after a move, and Show for a background tab. Chrome
  on macOS reports `PageEvent::KeyOffered`. If a page keeps a shortcut for 0.6 seconds, the note offers Edit
  Shortcut. Check `note-archived-undo`, `note-moved`, `shortcut-kept`.
- Command-click (Control-click on Windows and Linux) or middle-click Back or Forward to open a history entry in a
  background tab. Command-click or Control-click Reload to duplicate the tab. Check `nav-click-back` and
  `nav-click-reload` (Windows and Linux).
- Paste URL as New Tab (⌥⌘V) and sidebar text drops resolve an address or search. Patch 0042 delivers
  `ExternalLinks` on Windows and X11. Check `paste-url-new-tab` and `sidebar-text-drop`.
- Shift-Delete or the × removes a visited page from command bar suggestions until the next visit. Check
  `suggestion-remove-typed` and `suggestion-removed`.
- `SmallWindowSource` keeps the original session store and Space. A manual close or timeout archives the final page
  there. Sign-in, incognito and handoff to a tab skip the archive. Check `small-window-archive-closed` and
  `small-window-archive-section`.

- Find in page (`BrowserFindBarNSView`), the tab switcher (⌃Tab, `BrowserTabSwitcherNSView`), link status pill
  (`BrowserLinkStatusView`, 0.45 s delay, 0.2 s in), the page loading bar (pulse and highlight cycle, spring open, 0.33 s close), the mini
  player (0.2 s grow, 0.17 s shrink), Capture Area and the capture card, the update toast (spring 0.6 / 0.4, open
  0.33 / 0.7), the sad tab, JavaScript dialogs and HTTP sign-in, before-unload confirmation, site permission
  prompts (`BrowserSitePermissionPromptView`), password prompts, download rename. GPUI, by piece: the link status
  pill, Capture Area and the capture card, and the tab switcher have rows below (`link-status` 0.1 %,
  `capture-area` 0.5 %, `tab-switcher` 0.4 %); the mini players are under **Footer, Library and the rest**
  (`mini-player` 0.2 %), the download rename is Max's Tidy Downloads card (`window/max.rs`, under **Max**). Without
  a row of their own: find in page (`ui/find_bar.rs`, a bar over the page's top trailing corner; `find-open`,
  `find-typed`, `find-next`, `find-closed` 0.1–0.2 %) and the page loading bar (`ui/loading_indicator.rs`: it
  breathes, opens into a track with a passing highlight, closes at the end; `slow-loading` 0.1 %, frame for frame
  with `slow.html`), all 2026-12-08. Site permission and password prompts are the shell's own
  (`ui/permission_prompt.rs`, `ui/password_prompt.rs`, under **Chrome engine on Windows and Linux**), on the Mac
  too; Chrome anchors its own dialogs (JavaScript dialogs, the before-unload confirmation, the HTTP sign-in prompt)
  to its hidden window over OpenArc's ([chrome-engine.md](chrome-engine.md)) in both interfaces.
  - Sad tab (`BrowserSadTabView`, `BrowserChromeModel+CrashedTabs`). The Mac's Chrome engine reports a renderer
    that crashed or was killed (`PageEvent::RenderProcessGone`, from `chromePage:renderProcessTerminatedWithErrorCode:`,
    which the shell's layer dropped: the page stayed empty). GPUI (`window/sad_tab.rs`): the crash page in place of
    the page or its split pane, a 28 pt triangle, "Tab crashed. Maybe reload the page?" with "reload" as a link, and
    "Error code: N" (Chromium's termination status); a tab that crashed out of sight loads again when selected, and a
    pane shown beside it shows the crash page; the link, Reload or a new load bring it back, and the window keeps the keyboard
    while it shows (the dead page's view swallowed ⌘R and ⌘[). Steps: `sad-tab-page` then `sad-tab` (the copy's page
    renderers killed, `kill_renderers`), `sad-tab-reloaded` (⌘R), `sad-tab-back`: 0.2 %, 0.1 %, 0.1 % (2026-12-08).
    A Peek card or small window whose page crashes closes, as the Mac app's (`BrowserPeekChromePageDelegate`), the
    card without its page's picture: `crash-peek-gone` 0.2 %, `crash-small-window-gone` 0.3 %, then Reload
    0.1 % (2026-12-08). Any window of ours closing while the app is in front leaves the keys with the browser window
    highest on screen (`windows::give_keys_to_front_browser_window`), as AppKit makes the next window key: GPUI
    could leave none key, and ⌘R after the small window closed reloaded nothing (front mode, 2026-12-09:
    `crash-small-window-reloaded` 79.5 % before, 0.2 % after; `devtools-right` 57.6 % and `devtools-right-closed`
    79.5 %, which followed it, 0.2 %). CEF, WebKit, Ladybird and the Windows and Linux Chrome engine do not report it yet.
  - HTTP sign-in. Both interfaces show the Chrome engine's own prompt (Sign in, Username, Password, Cancel, Sign In)
    over the page. In the shell the engine's hidden window, which holds it, never followed the shell's window when
    the page had not gained focus there since launch, and the prompt stayed off screen; the shown page that starts
    loading with the keyboard now takes it again in the engine too (`PageSurface::refocus`, `set_focus`). Steps on
    `auth.html` (HTTP Basic, `parity` / `secret`): `http-sign-in` 0.2 %, `http-sign-in-filled` 1.1 % and
    `http-sign-in-back` 0.7 % (2026-12-08). The save-password prompt then (`ui/password_prompt.rs`) is drawn as
    `BrowserPasswordPromptView`: `BrowserNativeMaterialPanel`'s tint, 1 pt border and shadow, the system's push
    buttons with none the default (24 pt bezels in 28 pt frames, their title's width and 32 pt), the labels' 2 pt
    inset, and the site's host without its port, as `BrowserSavedLogin.host` (the port cut the title short). A page
    that finished loading and named no icon, as the 401 page, shows none in its row rather than its site's recorded
    one, the previous page's (`favicons::note_loaded`). Then `http-sign-in` 0.2 %, `http-sign-in-filled` 0.3 %,
    `http-sign-in-back` 0.3 % (2026-12-08). The scenario has no other step with the prompt: Save would write the
    AppKit copy's sign-in into the login keychain.
  - "See what's new" card after an update (`BrowserWhatsNewCardView` in the sidebar footer, above the update toast;
    GPUI `window/whats_new_card.rs`), its state in the core (`whats_new`) and the defaults both read
    (`browser.whatsNew.lastRunVersion`, `browser.whatsNew.hintVersion`): the app's icon (40 pt, drawn once at the
    screen's pixels in AppKit), "Updated to 0.5.12" and "See what's new" laid out as a downloads tray row, a quiet fill
    that deepens under the pointer, and a 20 pt row cross. A click opens `https://openarcbrowser.app/releases#<version>` in a
    new tab and takes the card away in every window; Help ▸ What's New in OpenArc and its command (`whatsNew`) open
    the same page. `whats-new-card` starts both copies again with 0.5.11 stored as the last version run: the window
    0.2 %, the card alone 1.5 % (GPUI's text advances without SF's tracking), and both open the notes at `#0.5.12`
    (2026-12-12). Windows and Linux: `checks.py`'s `whats-new-card` and `whats-new-opened` through the control
    file's `whats-new-launch` and `whats-new-press`.
  - Update toast (`BrowserNativeUpdateToastView`, the sidebar footer). On the Mac the shell runs the AppKit
    interface's own `BrowserUpdateController` in the app it runs in (`BrowserGPUIUpdates.swift`, `OpenArcUpdates`,
    `openarc_native::updates`, `ui/updates.rs`): the same Sparkle feed, channel, edition and Wi-Fi policy. GPUI
    (`window/update_toast.rs`): the 24 pt pill over the dock 7.5 pt above it, the list making room at once, rising
    32 pt on its spring (0.6 / 0.4) with the fade; 0.3 s under the pointer, while the window is active, it opens
    into the 88.5 pt card (spring 0.33 / 0.7, closing 0.21 / 0.9) with Automatic Updates and the gradient button
    (restart into the update, or open its download); it fades over 0.1 s when it goes. A parity copy shows it
    without an update (`OPENARC_PARITY_UPDATE_TOAST`, read only beside `--parity-background`): `update-toast`
    0.3 %, `update-toast-failed` 0.3 %, `update-toast-gone` 0.1 % (2026-12-08). Not checked live: the open card
    (AppKit opens it only in the active app, which a run leaves to the person), the rise frame for frame, and a
    real update's restart (Sparkle relaunches the bundle without arguments, into the interface Settings pick). On Windows
    the shell's own updater (`Desktop/openarc-update`) fills the same toast for an installed build
    ([releasing.md](releasing.md#windows)), and so does Linux's ([releasing.md](releasing.md#linux)).
- Link status pill (`BrowserLinkStatusView`). GPUI (`window/link_status.rs`): the address the engine reports for the
  link under the pointer in the shown page (`PageEvent::StatusChanged`), without its scheme, `www.` or trailing slash,
  in 11 pt white on black at 85 % with a white 15 % line, 22 pt tall, 6 pt inside the page's bottom leading corner,
  as wide as its text plus 24 pt and at most 60 % of the page, truncated in the middle. It shows 0.45 s after the
  pointer reaches a link (the window's first at once, as AppKit's first visibility change does, then fading in over
  0.2 s), follows from link to link at once and fades out over 0.1 s keeping its address. Steps `link-status` 1.0 %
  and `link-status-gone` 0.9 % (with the Max steps: the agent's `hover`; the rest is Today's headings, worded per copy),
  the pill's fill, line and text on the same pixels. On Windows and Linux, where the page's window covers the window's
  drawing, the pill marks its place (`over_pages`) and the page holder leaves it out, so it shows over the page
  (`linux_check.py`'s `link-status`, the address of the link under the pointer, 2026-12-10; `windows_check.py`'s
  too, where Chrome reports the link only under the system's pointer, which the check moves there).
- Capture… (`BrowserAreaCaptureOverlay`, `BrowserCaptureCardView`), from File ▸ Capture… (⇧⌘2) and the site control
  center's Capture. GPUI (`window/area_capture.rs`): a window of its own over the page (pages cover the browser
  window's drawing) shows the page's picture (the engine's `capturePreviewWithMaximumPixelWidth:`) in gray at three
  quarters of its brightness with the hint at its bottom; a drag outlines a part in color with a white line, the
  element under the pointer (the page's `elementFromPoint`) shows in color in the dark frame with its camera, and a
  click takes it; Escape or a click beside the page cancels. The part comes from the engine
  (`capturePictureWithFraction:` through the shim), so nothing asks for screen recording, and opens in the card
  where it was outlined over the gray page: the Send To menu beside it filters as the person types, arrows and
  Return choose, and Save to Library (the core's capture store), Copy, Save…, Send via Messages…, Edit (Preview,
  whose saves come back into the card and the Library), Retake and New Easel do what the Mac app's do. The Easel's
  capture button outlines on the page beside the Easel in a Split View and the part joins the Easel (in a pane, the
  pane's page is the one captured). `capture-area` 2.1 % (AppKit's first-time hint about ⇧⌘-dragging over it),
  `capture-area-closed` 0.2 %, `capture-area-card` 0.6 % (pointer: a real drag over the article), the harness
  composing the GPUI copy's windows. Holding Shift-Command and dragging over the page captures that part to the
  clipboard: a local event monitor of the window (`oa_page_tools_watch_capture_drag`) keeps such a press from the
  page, starts Capture once the pointer moved 4 pt and feeds the drag to its overlay; a press that never moved goes
  to the page. The first Capture from the menu says so at the window's corner, drawn in the capture's window
  (`capture-area` 2.1 % -> 0.7 %). Copy, and a Shift-Command drag, play the screenshot sound (Settings' sound
  effects) and show the copied picture's note with Save and Share. Left: the Shift-Command drag and Copy's note are
  checked by hand only, as both would put a picture on the clipboard of the Mac running the check; the Easel's
  capture button unchecked in the harness (it needs a Split View with an Easel).
- The tab switcher. GPUI (`ui/tab_switcher.rs`, `window/switcher.rs`): Control-Tab opens the core's
  `switcher_cards` (the tab shown, the tabs picked latest, then the rest by last use, a tab saved without one counting
  as used when the window restored it; pinned tabs closed back to their rows left out; a Split View one card of its
  panes) 50 ms later, centered over the window: AppKit's 180 × 156 pt cards in a panel sized to them, the chosen card
  in the Space's key color at 30 % or the plain selection with its ring, a page without an icon showing a globe. Tab
  and Shift-Tab (or Control-`) move the choice, letting go of Control shows the chosen tab, Escape leaves it
  (`tab-switcher-grave`, by name). Each card shows the page
  as its engine drew it when the window left the tab or opened the switcher (the Chrome engine's
  `capturePreviewWithMaximumPixelWidth:` at 480 pixels, turned to sRGB), cut around its middle to its frame; a tab
  never shown has the outline of a page with its title (`tab-switcher`, `tab-switcher-next`, `tab-switcher-back`
  0.4 %, `tab-switcher-chosen` 0.1 %, `tab-switcher-again` 0.3 %; the steps hold Control with `flags`, a
  flags-changed event posted to the process). A note's or an Easel's card shows its view as the window last drew it,
  as AppKit draws such a view: when the window leaves it or opens the switcher, the window's last frame is rendered
  again off screen (`Window::render_to_image`, GPUI patch 0017, no screen capture) and cut to the view, at most 480
  pixels wide (`note-switcher` 0.8 %, `easel-switcher` 1.1 %; the GPUI copy takes Control-Tab's action through the
  control file there, as a background window's GPUI view never sees Control-Tab, which the system keeps for its key
  view loop). On Windows and Linux the panel shows over the page (the page holder leaves it out, `over_pages`),
  Control-Tab is kept from pages with the window's other shortcuts, and as a page's own window keeps Control's
  release from the shell, the switcher watches the keyboard's state while it is open (`openarc_native::control_down`:
  the UI thread's key state on Windows, the X server's modifiers on Linux) and shows the chosen tab once Control is
  up (`switcher-from-page`).
- Floating menus (0.1 s in, 0.07 s out, scale 0.95 around the tail; `BrowserFloatingMenu`). GPUI
  (`ui/floating_menu.rs`, the + over the dock): on the Mac its window grows from 0.95 around the tail (30 pt in from
  its trailing edge, at its bottom) over 0.1 s while it fades in over 0.05 s, and shrinks back while fading out over
  0.07 s, on the menu's ease (0.215, 0.61, 0.355, 1), at once with Reduce Motion (`openarc-native`'s
  `menu_appear`, `menu_disappear`); a choice, its button again, a click elsewhere or Escape close it so. Recorded at
  120 fps on the run's display: `create-menu-open-motion` 67 / 67 ms and `create-menu-close-motion` 50 / 50 ms from
  the first moving frame to the last, the curves on each other; `create-menu` 4.6 % at rest (2026-12-08). It faded
  in over 0.05 s without the scale and went at once before. Elsewhere it fades in over 0.05 s and goes without
  motion. Its window, as every pop-up window of the shell over a browser window (the create menu, popovers, the
  icon picker and theme editor, the folder preview, tooltips, the Boost editor, site controls, Peek, Capture Area,
  plugin views, an extension's popup), is a child window at its parent's level, just above it
  (`oa_native_attach_child_window`), as AppKit's: a covered window's pop-up stays covered, where GPUI's pop-up level
  (`NSPopUpWindowLevel`, 101) put it over every app. Checked in the run's window list (`kCGWindowLayer` and order,
  2026-12-08): the create menu, theme editor, Boost editor and site controls at layer 0 directly above their window
  in both copies. The small window's bar and the video window stay floating, as AppKit's. AppKit's menu showed over
  other apps only from a background copy started without `--parity-background` whose window others covered.
  GPUI makes a pop-up with `titlebar: None` a titled panel with a clear title bar, and in the active app that title
  bar draws a light top edge: a hairline along the top of each clear pop-up window, 32 points above a tooltip's
  bubble, so it ran across the page while a tooltip or the site control center (with its button's tooltip) showed,
  and went with them. A capture of the browser window alone showed nothing: the line was the pop-up's. The shell hides
  such a pop-up's title bar container, as it hides the browser window's (`OpenArcHidePopupTitlebar` in
  `oa_native_ignore_mouse` and `oa_native_attach_child_window`). Found in a read-only recording of a front copy
  (2026-12-09): the line sat exactly on the top edge of the tooltip window over the site controls button, the only
  window that changed; background copies never draw it, as the title bar shows the edge only in the active app.
- Split View: panes, divider, pane bars (`BrowserSplitDividerView`, `BrowserSplitPaneBarsView`). GPUI: groups by
  the core's `split_view` rules (`session/split.rs`), kept in the session as the Mac app keeps them; Open in Split
  View puts the tab after the shown one's last pane and shows it, Add Split View asks the command bar for the page;
  the panes lie a content inset apart (`window/split.rs`), each with its 32 pt bar (back, forward, reload on the
  focused pane, the site in the middle copying the link, close) and the focused one ringed with its grip; the
  dividers drag the sizes (220 pt at least, snapping to equal within 14 pt, a double click evening a pair); a click
  in a pane's page or its sidebar chip focuses it; the sidebar shows the group as one row of chips at its first
  member's place in the sidebar; closing a pane dissolves a split of two, while a pinned pane closes back to its
  row and stays in the split unshown until it is shown again, as AppKit's engine leaves out a pane with no page
  (`split-open` 0.4 %, `split-closed` 0.2 %, `split-add-closed` 0.2 %). The focused pane's grip drags it to the
  place under the pointer, the pane it would land on outlined (`split-pane-drag` 0.4 %); the pane bars take their
  clicks themselves, so a press there never drags the window: they have no window drag layer, as AppKit's bars
  answer `mouseDownCanMoveWindow` with false (`split-pane-drag` 0.0 % with the window keeping its title bar strip). View's
  Add Split View (⌃⇧=), Close this Split Pane (⌃⇧-), Separate Page from Split View, Separate All Tabs, Convert to
  Vertical or Horizontal Split View and Expand Current Split (the focused pane as a page alone, Show All Split Panes
  bringing the others back) work, enabled as AppKit enables them (`split-vertical` 0.4 %, `split-expanded` 0.2 %,
  `split-all-shown` 0.4 %). Add Split View shows a ring around the empty pane and the search placeholder at the top. Choosing a page from the centered command bar fills the pane and closes the Library. The focused
  pane glows under its ring. The split row's menu is AppKit's `splitMenu` item for item (`split-row-menu` 0.0 %):
  Separate All Tabs, Add Split View, Convert, Move to (the panes together), Rename Split View… in AppKit's alert
  (the row then shows its icon and name, the panes as icon chips at its end: `split-rename` 0.4 %, `split-renamed`
  0.3 %), Change Icon… with the picker and No Icon, Archive Split View, and per pane Separate Tab from Split, Copy
  Link, Mute and Close Tab. A sidebar tab dragged over the page shows the half it would take (the accent color at
  12 % in a 2 pt ring), on the edge it is near (a third of the page, at most 80 pt from the sides and 50 pt from the
  top and bottom) or, on a page not split, the nearer half; a split takes it only along its own orientation. Let go,
  it opens there in a Split View, before or after that pane (`page_drop_at`, tested). Checked live in GPUI; the
  AppKit copy starts that drag as a system dragging session, which the harness's posted events do not start, so
  `parity.py` has no step for it yet (its drag steps take `hold`, capturing while the element is held, and `slow`).
  In the middle of a shown split's pane the whole pane lights up and the tab takes its place, keeping its size,
  as `replaceSplitPane`. Over a page not split, the page slides to the other half a pane gap away (0.2 s, timing
  (0.2, 0.9, 0.3, 1), at once with reduced motion), keeping its size at its clip's top left, and the place it left is
  outlined in a 1.5 pt ring of white at 45 %, as `movePageAsideForDrop` and the bars draw it; it slides back when the
  tab leaves the page. The clip needs no patch: GPUI already puts each native view in a container clipped to its
  element's content mask, which the page's frame moves with while no offset moves the view (`page-aside` 1.4 %, the
  GPUI copy drawing its drag chip where the system's drag image is not captured; `page-aside-dropped` 0.6 %; pointer,
  with Option held, as a press without it shows the tab in both interfaces). A drag started with a modifier key held
  leaves the tab unselected, as AppKit's press does.
- Developer Tools docked beside the page; extension side panel (0.08 s). GPUI, on the Mac:
  - Docked Developer Tools (`window/devtools_dock.rs`, `openarc_native::devtools`,
    `shim/openarc_native_devtools_mac.m`), as `BrowserTabController`'s: the windows are noted before the request,
    and the engine's tools window that appears (the Chrome engine's titled views window, or CEF's) becomes a
    borderless child of the browser window beside the page at the side `browser.devtools.dockSide` names (0 right,
    1 bottom, 2 left), 32.35 % of the page's frame and at least 240 pt, the page's frame shrinking beside it and the
    corners the tools share with it rounded. The tools keep the frame they were laid at when the engine sets the
    bounds it saved after showing them (it did, leaving them 640 by 608). A 5 pt handle on their inner edge drags
    the share for every window, a double click resets it, and its menu docks them to another side or undocks them
    (3: an 800 by 600 window of their own over the browser window); View ▸ Developer ▸ Dock Developer Tools to Right
    shows only then. They hide while another tab or a Split View shows and close with their tab; the item again
    closes them. Tools the engine opens without a request (the Chrome engine's page menu's Inspect, or tools that
    show after the request stopped waiting) dock too, in both interfaces: a tools window that is shown or becomes key
    docks beside the shown page whose address its title names once loaded (`oa_devtools_watch`, `title_inspects`;
    AppKit's `BrowserDevToolsWindowTitle`), and choosing a side again docks tools in a window of their own; checked
    by skipping the request in each copy under lldb, the tools docking at 363 by 840 at the right (2026-12-09).
    Steps (both copies started again with each side): `devtools-right` 0.2 %, `devtools-bottom`
    0.2 %, `devtools-left` 0.3 %, `devtools-window` 0.1 %, each `-closed` 0.1–0.2 %, the tools' window frames the
    same in both (337 by 800 at the right and left, 1042 by 259 at the bottom, 640 by 640 undocked);
    `devtools-window-menus` 0.7 %: Dock Developer Tools to Right in both, only Enter Full Screen's shortcut reading
    ⌃⌘F in AppKit and F in GPUI while the undocked tools are there (2026-12-08). In a Split View each pane's tools
    lie in its pane under its bar, off the focused pane's ring, as AppKit lays them (`devtools-split-open` 0.4 %,
    run by name after `agent-consent`, 2026-12-10). The shell's CEF pages open their tools in a window of their own
    (Console and Network panels, the element picker, as AppKit's CEF tabs), which docks as the Chrome engine's does
    (`OPENARC_PARITY_ENGINE=cef` `devtools-right` 0.6 %, the panels' own state apart). A tab dropped on another
    window's docked tools or Peek card goes to that window (`window_number_at` counts a child window as its parent,
    as AppKit's `onMoveTabsToWindow` does). Ladybird's tools are Firefox's, outside both interfaces, and WebKit's Web
    Inspector docks inside its page in both. On Windows and Linux the Chrome engine's tools window (Chrome's own,
    "DevTools - " and the address; WebView2's and WebKitGTK's inspectors too) docks the same way
    (`openarc_native::devtools`, `devtools_other.rs`): it becomes a child of the browser window (an X11 holder on
    Linux) beside the page at Settings' side, Chrome's title bar and edges cut away (the page's own child window
    tells how far on Windows, `_GTK_FRAME_EXTENTS` on Linux); a 400 ms timer docks tools opened without a request
    and lets go of docked ones that closed, and docked tools leave a closing window first. `linux_check.py` and
    `windows_check.py` `devtools-docked` and `devtools-closed` pass (the checks' state counts docked tools,
    2026-12-10). Docking them found a GPUI crash on Windows: a message for a child of another top-level window of
    the process (the tools window's own children) made `pre_translate` read that window's user data as GPUI's
    (`patches/0030-windows-pre-translate-own-windows.patch`). Their handle is the window's own there: the tools leave
    its 5 pt on their inner edge to the browser window (their window covers whatever GPUI draws), so a 5 pt strip of
    the window shows between page and tools; it drags the share (the held handle follows the pointer anywhere in the
    window), a double click resets it, and its menu (the Mac's four items, the side in force ticked, in the shell's
    pop-up menu) docks them to another side or undocks them (`render_devtools_handles`). `linux_check.py` and
    `windows_check.py` `devtools-handle-menu`, `-bottom`, `-menu-again`, `-right` (the handle a 5 pt row over bottom
    tools, a column beside others) and `-dragged` (dragged 120 pt, the tools widening with it) pass (2026-12-10).
    Only the corners the tools share with the page's frame are rounded on Linux too (the X11 holder takes a corner
    mask, `PageHolder::place_rounding`), and on both the page's holder keeps the corners beside the tools square as
    the Mac's page view does (`PageSurface::set_corner_radii`; Windows' holder region, Linux's holder shape), so do
    a page that fills the screen and the extension side panel's page under its header. Under a window manager the
    tools window is found three levels below the root (KWin puts a wrapper window between its frame and the client),
    where it was looked for two levels down and never docked (KWin 5.24 on Xvfb, 2026-12-11: docked at the right,
    the page's left corners and the tools' right corners rounded, the four between them square). Windows' page
    corners beside the tools are built but not yet seen live. As on the Mac, the Chrome engine now hands the tools'
    window over before it shows it (`oa_chrome_more_events`' `devtools_will_show`, appended after version 11 without
    a new version; `openarc_chrome::embed::set_devtools_shown`): Windows gives it an empty region and Linux keeps it
    unmapped in a parking window of the shell's, out of the window manager's hands, until the next frame docks it
    (`openarc_native::devtools::hand_over`), so it no longer shows as a window of its own for up to the 400 ms timer.
    Docked tools show the frontend's close button, which closes them (`page_context_command`'s
    `devtools_dock_side`, which the shell sends at start and with each side). Steps `devtools-again` (no top-level
    tools window in 2.5 s of samples on Linux; Windows' list cannot tell the empty region apart) and
    `devtools-close-button` (a click on the button closes the docked tools) pass.
  - Developer Tools dock before they first show (2026-12-12): the engine hands the tools' window to the app before
    Chrome orders it in (`chromePage:willShowDevToolsWindow:`, `patches/devtools-undocked.patch`), from View ▸ Developer
    ▸ Developer Tools, ⌥⌘I, Inspect Elements and the page menu's Inspect alike. AppKit docks and lays it out there; the
    GPUI shim makes it an invisible child of the page's window (`openarc_chrome::set_devtools_shown`), and
    `oa_devtools_place` shows it once laid out. Before, the engine showed a 640 by 640 titled window over the browser
    window for 0.1–0.3 s (or until the frontend titled it, for Inspect) and the app restyled it after: the copy's window
    list now has only the docked frame from the first sample (337 by 800 inside the browser window, both interfaces),
    and neither zooms in (`animationBehavior` none). Chrome's own Show then makes the docked tools key and focuses the
    frontend, as a second Inspect did, and a click in docked tools that are not key makes them key before it reaches
    them (a local event monitor in both), so the first click on a tab acts. Docked tools show the frontend's close
    button at the toolbar's end, which closes them (the frontend never docks itself: Chrome's docked layout keeps room
    for the page and puts device mode's toolbar there). Steps over the engine's DevTools port (`devtools_step`;
    background clicks and wheels do not reach a Chrome window of a background app): `devtools-right` 0.6 %
    (`watch_windows`: no window outside the browser window for 2.5 s in either copy), `-scrolled` 0.1 % (the wheel over
    Styles), `-computed` 0.1 % and `-styles` 0.1 % (the tabs under it), `-close-button` 0.1 % (both closed), `-again`
    0.6 %, `-closed` 0.1 %.
  - Extension side panel (`window/side_panel.rs`), as `BrowserExtensionSidePanelNSView`: an action that asks for
    the panel (`chrome.sidePanel`, or one that ran by itself or failed with a `side_panel.default_path`) opens the
    extension's page beside the page's frame, 360 pt wide, 8 pt past it and as tall, a 38 pt header with its icon,
    its name (12.5 pt semibold) and a 24 pt close button, the page below with its bottom corners rounded. It slides
    in from the window's edge while fading in, page and all, on the sidebar's curve (0.08 s), the page making room
    at once; its close button takes it away in the next frame, as AppKit's goes; its page closing closes it.
    Recorded side by side from Extensions ▸ the run's extension (`parity/side-panel-extension`, a fixed key, loaded
    with `--load-extension` and pinned): `side-panel-open` 116.8 ms in AppKit and 116.4 ms in GPUI from the first
    moving frame to the last, the curves on each other; `side-panel` 0.3 %, `side-panel-close` one frame in both,
    `side-panel-closed` 0.3 % (2026-12-08). The panel takes the side area the Mac app's chat panel shares with it
    (`BrowserWindowChromeLayout.extensionFrame`): the page's trailing reserve is the panel's, and the chat's goes on
    beyond it at the window's edge. The 8 pt gap before it is its resize handle, as AppKit's `extensionResize`:
    dragged toward the page it widens the panel, the page following, between 280 and 560 pt, its line showing once
    the pointer rested there 0.5 s or while it drags, and a double click gives the panel its 360 pt back
    (`side-panel-resize` 0.2 % held 100 pt in, `side-panel-resized` 0.4 %, `side-panel-resize-narrow` 0.2 % stopped at
    280 pt; pointer, 2026-12-10). On Windows and Linux the panel's page is a page holder beside the page's (the
    Chrome engine runs the extension's `chrome.sidePanel`): `linux_check.py side-panel` opens the parity side panel
    extension's from its action, and `windows_check.py side-panel` on Windows (2026-12-10).

### Footer, Library and the rest

- Library button with the downloads tray on hover, download flight badge, Library window
  (`BrowserLibraryNSView`, spring 0.2 s, the sidebar fading and scaling around it), Archive window.
  The next visit to Library opens Downloads with the new file first. A fresh tab that only downloads a file closes
  once the browser confirms it has no page history. An existing tab stays open. To test from Split View, run
  `split-add`, `split-add-typed`, `direct-new`, `direct-typed`, and `direct-library` in order.
  GPUI: the Library button draws AppKit's `BrowserLibraryButtonGlyph` (`library_glyph.rs`, tiny-skia): a box with a
  star, a dot and a triangle, matching it at rest to a few pixels; on hover the star stands up and glows while the
  dot and the triangle duck and pop (0.6 s), leaving lays it flat (0.3 s), and the button's press pulls it in; a
  running download shows its arrow instead. Its hover shows the downloads tray (`window/library_tray.rs`, as
  `BrowserDownloadsTrayView`): 0.15 s after the pointer arrives, the download folder's newest files and the running
  downloads rise from the button over the list (0.19 s) while the list fades out (0.1 s), and sink back (0.12 s)
  before it returns (0.14 s); a row opens its file, its menu copies it, sends it with Messages or AirDrop (those that
  can take it, with the services' images), opens it in the app named after it ("Open in Preview"), shows or trashes
  it, a running one shows its ring and Cancel. The list above turns transparent from the tray's top and fades back
  in over 155 pt, as AppKit's mask over it (`BrowserDownloadsTrayListFade`, GPUI's `ContentFade`), so it fades the
  same over a blurred window background; a row's date reads the file's creation time where AppKit reads when it was added to the folder (a minute apart in
  the run). A click on a file opens it in the file viewer with the tray's other viewable files beside it, or in
  the system's app (as the Library's rows, below), and Space on it previews it in Quick Look; its menu's Remove from List takes it out of
  the tray and leaves it in its folder, an older file taking its place (kept where the Mac app keeps it,
  `browser.downloads.hiddenTrayPaths`, the newest 300); a running download's Cancel shows its hover background while
  its row is hovered; a file that is no picture shows its QuickLook thumbnail (a document's page), its icon until it
  comes (`tray-remove`). A finished file's row in the tray or the Library drags out past 4 pt, leaving a copy
  wherever it lands (a file promise with the file's address, as `BrowserDownloadFileDrag`; it shows the file's icon
  while dragged, where AppKit shows the row); resting on a tray row shows the file's full name at the row's trailing
  corner (`tray-tooltip` 4.1 %, the downloads' ages). The Library button's tooltip shows while the tray comes in
  (its rows passing under the resting pointer take neither its hover nor its tooltip) and again once a row's menu
  closes (`library-tooltip` 4.3 %, `tray-remove` 0.5 %). Left: the drag out is checked by hand only.
  GPUI: the Library (`window/library.rs`) takes the sidebar's place from Window ▸ Open Library… (⇧⌘L), View
  Downloads (⇧⌘J) and the Library button (Downloads while one runs), sliding in on the 0.2 s critically damped spring
  while the sidebar fades and the page makes room; moving to or from Spaces widens or narrows it on the same spring.
  The column of sections is 112 pt wide with a shade that lightens toward a 1 pt light edge, bold labels and its own
  selected and hover fills; its icons are drawn in parts as AppKit's `BrowserLibrarySectionIcon` (tiny-skia,
  `window/library_icon.rs`), filled while chosen, and the section that becomes shown plays its motion (0.33 s,
  Boosts 0.43 s, 120 pictures a second; the `library-downloads` and `library-spaces` recordings show the same
  pictures as AppKit's). Exit Library, the window controls, the search field (a dimmer 17 pt magnifier and a 14 pt
  medium prompt) and the filter (14 pt); rows 56 pt high with 14 pt names over 12 pt details and a brightening
  hover, under 12 pt day headers; Downloads by day with Finder's file icon and, once finished, the file's kind and
  site ("Zip Archive from github.com"); a card per Space like its sidebar on its theme, 28 pt in and 24 pt apart,
  the window's profile in a chip after its name and a brush for its theme, a click going to it (`library-open`
  0.4 %, `library-downloads` 0.4 %, `library-easels` 0.4 %, `library-spaces` 0.6 %, `library-closed` 0.2 %,
  `manage-spaces` 0.6 %, `archive-library` 0.6 %). AppKit's copy, recorded, shows Spaces at their full width at once
  rather than on its spring; the shell keeps the spring the timing table gives.
  A sideways two-finger swipe over the open Library goes back to the sidebar, as AppKit's `libraryScrollObserver`:
  the gesture's axis comes from its first moving point, so up and down still scroll the section's list; the Library
  follows the fingers to the left at half their distance and closes when let go after a quick swipe (under 0.5 s)
  or past half its width, else goes back; Spaces' cards keep a swipe while they can scroll its way. Checked with
  phased gestures posted to the copy's window in the background (Archived Tabs: a slow short swipe goes back, a
  quick one closes).
  A Today tab closed by hand goes to the profile's Archive in the same write as the session, as the Mac app archives
  it; Archived Tabs lists them by day with a filter by Space and by how they closed (Closed manually, Archived
  automatically, From a deleted Space or folder: the core's `CoreTabArchiveCloseKind` on each entry), a
  click restoring the page as a new tab last in Today, shown, and the row's menu restores or deletes it; a row shows
  the page's icon or its site's as the profile recorded them, else the plain square without asking the icon service,
  as AppKit's (`archive-closed`, `archive-section` 0.4 %, `archive-restored` 0.2 %); a phone's tab and a Boost's tile
  the same (AppKit's Boost tile showed only the square and now shows the recorded icon too), a Space card's rows
  each tab's icon as its sidebar row has it (the icon service's included) or the globe. A download row's menu, from a right click or its "…" while the pointer is over it, is the Mac app's (Open or Open Image, Copy File or Copy Image, Show in Finder, Remove from
  List, Move to Trash; Cancel Download while it runs); a Space card's ✎ edits its theme and its "…" and right click
  show the Space's menu (`library-space-menu`); a card dragged along the strip follows the pointer on a shadow,
  inside the strip, while the others make room at the place under the pointer and that place is outlined; let go,
  it lands there, and outside the strip, or on Exit, it dims and goes back (`library/space_drag.rs`, as AppKit's
  `BrowserLibrarySpaceDrag`, both asking the core's `library` for the place; each new place taps the trackpad on
  the Mac; near the strip's side edge the cards scroll). The step's end state: `library-card-drag` 0.6 %, measured
  before the cards made room, also with the pointer
  in front mode on 2026-12-09; the press waits until the copy is active and topmost there, as a press on an inactive
  AppKit window only brings it forward, and the sidebar after it
  shows the selected Space, `library-closed` 0.2 %). Media lists the pictures in Documents, Desktop, the screenshots folder, the captures and the download
  folder (Settings' hidden ones left out, `hiddenMediaSources`), newest first, at most 120, as 132 pt tiles two to
  a row, each picture made small with ImageIO (`thumbnail_png`, as `BrowserImageThumbnailer`) and fitted in a
  white frame; a click opens it, its menu shows it in Finder (`library-media` 0.3 %: the scenario hides
  Documents, Desktop and screenshots, whose reading would stop a copy on a permission prompt, and puts two
  pictures in the run's downloads). The folders are read off the main thread, one read at a time, the pictures read
  last showing until it ends, and again each time Media opens: macOS holds a read of Documents, Desktop or Downloads
  while it asks the person for access, and the window keeps drawing meanwhile. So are the downloads tray's files,
  Max's renames of downloads, and a download row's thumbnail, which no longer checks the file on the main thread. Easels shows a card per Easel, the latest changed first: a framed panel with the
  pink Easel mark over its bold name (three lines at most); a click opens it, its menu has Open and Delete Easel…
  (`easel-library` 0.4 %; the fixture's run starts with none, so `library-easels` shows the empty state). Boosts and
  Boosts lists each Boost, several of one site on rows of their own (`boost-library` 0.6 %, `boost-two-library` 0.6 %,
  `boost-two-switch` 0.6 %); Mobile lists the tabs of the account's phones and tablets that sync brings
  (`ui/sync.rs` reads them from the profile's database after each change), under the day each was last used, the
  latest first; a click opens one here as a new tab and its menu has Open in New Tab and Copy URL. Archive ▸ From
  iPhone lists them too (fifty at most), and the command bar three among its pages. Checked with unit tests and
  against the empty state only: no device here makes mobile tabs. A finished download's row shows the file itself, as the tray does
  (the picture, or its QuickLook thumbnail; `library-download-thumbnails` 0.6 %). A click on a finished download, in
  the tray, the Library or the downloads list, opens a video, a song, a picture or a PDF in the file viewer over the
  window (`ui/file_viewer.rs`, `window/file_viewer.rs`, as `BrowserDownloadViewer`: the same card, bar and engine
  page, private and showing only the file; the core's `downloads::viewer` says which files each engine shows) and
  every other file in the app the system has for it (`ui::downloads::open_with_system`: `NSWorkspace`, ShellExecute,
  xdg-open). Space with the pointer resting on a finished download's row previews it in Quick Look on the Mac
  (`openarc_native::set_space_preview`, a key monitor); Windows and Linux have no previewer, so Space stays the
  page's. The checks stub the system's open with `OPENARC_SYSTEM_OPEN_LOG`: `download-open-archive` and
  `download-open-disk-image` (the request reaches the system, nothing mounts or unpacks), `download-open-video` (the
  viewer), `download-viewer-closed` (Escape; on Windows and Linux with the keyboard in the viewer, as the page keeps it once clicked), `download-space-preview` (Quick Look; the AppKit copy's row takes the
  hover from the real pointer only, so its half runs with `--pointer`), and `checks.py`'s `download-open-*` steps on
  Windows and Linux.
- Notes (`BrowserNoteEditorView`). GPUI: a tab at `openarc://notes/<id>` loads no page; the note's editor
  (`ui/note_editor.rs`, `window/notes.rs`) fills its page's frame or its Split View pane. The notes are the profile
  database's, read and written through the core's store (`notes.rs`), so both interfaces open the same notes; the
  core reads and writes their Markdown, finds them (`CoreNotesIndex`) and gives their snippets. The text is the
  shell's own document (`notes/document.rs`, unit-tested) with the Mac app's edits: blocks a paragraph at a time
  (Text, Heading 1–3, bulleted and numbered lists five levels deep with their markers, Tab and Shift-Tab), bold,
  italic, underline, strikethrough and links over a range or for what is typed next, the Markdown shortcuts typed in
  place (`# `, `- `, `1. `, `**bold**`, `_italic_`, `~strike~`), an address typed before a space linked, Return
  continuing a list or leaving a heading, Return or Backspace on an empty item stepping out of the list. The title
  (30 pt bold) and the text in a column 680 pt at most with the text view's metrics: lines of the font's height in
  whole points times 1.25 on device pixels, the spacing before headings and after each paragraph, the caret kept in
  view. The format bar shows over a selection (paragraph menu, the four marks, lists, link) with the selection's
  marks lit; the "…" menu has Copy as Markdown, Export as Markdown… (the file and its pictures in `attachments`) and
  Delete Note… with the Mac app's confirmation. Edits save 0.6 s after typing stops, at once when the tab leaves the
  screen and at quit; ⌘Z and ⇧⌘Z undo and redo; copy puts Markdown beside the text, paste reads Markdown, an
  address pasted over a selection links it, a PNG pasted alone becomes a picture. A click on a link opens it in a new
  tab. A note tab takes the note's title and the note symbol in the internal pages' blue, opens at the top of Today,
  skips the Archive when closed empty, and an empty note closed everywhere is deleted after 1 s. File ▸ New Note
  (⌃⇧N), New Note in Split View (⌃⌥N) and the + menu's New Note make one; the command bar lists notes matching typed
  text after the open tabs, with a line of their text. `new-note` 0.2 %, `note-typed` 0.3 %, `note-selected` 0.3 %,
  `note-formatted` 0.3 %, `note-italic` 0.3 %, `note-bulleted` 0.3 %, `note-link-typed` 0.4 % (the AppKit copy draws
  a numbered item's marker twice where a shortcut turned the line into the list, which GPUI does not copy),
  `note-search` 0.7 %, and the Markdown both copies keep after the run is the same, byte for byte; forty typed lines
  scroll to the same place line for line; a note with a picture between two lines, written into both profiles,
  lays out within a pixel of AppKit's. Checked live in GPUI: a note reopens after a restart, a click on a link
  opens its page, an empty note closed is deleted. ⌘K asks for the address in AppKit's alert: Add Link, Cancel and,
  while the selection starts in a link, Remove Link. Picture files dropped on the text come in where they are let go
  (a file the image decoder reads as it is, others as a PNG through ImageIO), and a pasted or dropped picture goes
  where the caret is, beside the text. A picture beside text is a box in its line, as an `NSTextView` lays out a
  text attachment (`note_editor/inline.rs`): as wide as it shows, standing on the text's baseline, its line as tall
  as the tallest picture over the text's descent; lines break after spaces and on either side of a picture, and the
  caret, hit testing, selection, the spelling marks and scrolling read those lines. GPUI's text shaping has no inline
  boxes, so the editor breaks such a paragraph itself and shapes each run of text between pictures on its own.
  `note-fixture` 0.7 % (a note of the run's own, run only when named: a picture inside a sentence that wraps, one
  that makes its line taller and two side by side). Up and Down step over the spacing between paragraphs to the next
  line, where from a paragraph's last line they went to the text's start or end. Edit's text services work in the note as in
  the Mac app's `NSTextView` (`note_editor/text_services.rs`): Undo and Redo name their step (Undo Typing, Paste,
  Cut, Delete), Delete, Paste and Match Style, Format ▸ Font, Make Upper Case, Make Lower Case and Capitalize (the
  selection or the word at the caret, each run keeping its marks), Start and Stop Speaking (the selection, or the
  field), and the system's spelling checker (`openarc_native::commands`, `NSSpellChecker`): Check Spelling While
  Typing marks misspellings with red dots and, with Check Grammar With Spelling, grammar with green ones, once typing
  pauses 0.3 s and the word at the caret is done; Check Document Now selects the next misspelling and moves the
  Spelling and Grammar panel to it, and the panel's Change and Ignore reach the note (the app's delegate takes
  `changeSpelling:` and `ignoreSpelling:` for it); Correct Spelling Automatically, Smart Quotes, Smart Dashes and Text
  Replacement finish what the typed character ends, Smart Links links typed addresses, Smart Copy/Paste adds and
  removes a space around a whole word, Show Substitutions shows the system's panel. They start as a fresh text view
  of that editor has them: checking while typing off, grammar with it on, correction as the system's Text Input
  setting, quotes, dashes and replacement off, links and smart copy and paste on; the items tick the focused note's.
  Fields take Delete, Paste and Match Style, the transformations and speech. `note-misspelled` 0.5 % (checking
  starts off in both). File ▸ Import Notes… and Export Notes… (`menu_commands/notes_transfer.rs`): Markdown, text and
  HTML files, folders of them and zip archives become notes, pictures beside a Markdown file and in an HTML file
  becoming the note's own, the files' dates kept, the first new note opening and the count told in a sheet; every
  note becomes a Markdown file in the chosen folder named by the core, its pictures in `attachments/`, its dates
  kept, and the Finder shows the first. HTML is read by the system's HTML reader into the core's runs. Writing
  Tools (macOS 15.2 and later): the window's view carries an `NSWritingToolsCoordinator`
  (`openarc_native::writing_tools`, `note_editor/writing_tools.rs`) whose delegate gives Writing Tools the focused
  field's text with its selection, the text's rectangles for its marks and the offset at a point, and puts its
  changes and selections back into the note, one undo step each; it gives no previews, so Writing Tools animates
  nothing over the text. The context menu's Show Writing Tools, Proofread and Rewrite run the app menus' own items.
  Not checked live: Writing Tools needs the copy in front (its items act on the key window's first responder), which
  the test cannot take while the Mac is in use. With Data Detectors enabled, a secondary click on a phone number,
  address or date asks `NSDataDetector` about that paragraph. The menu offers a copy of the full value and
  an action when an application handles the matching URL. The private hover menu is unavailable. A secondary click shows the text view's own context menu, item for item
  as `NSTextView.menu(for:)` builds it with the note editor's settings (`note_editor/context_menu.rs`): the checker's
  guesses for a misspelled word with Ignore and Learn Spelling, Look Up (the system's definition panel), Search With
  Google (in a new tab), the clipboard's items, and the Spelling and Grammar, Substitutions, Transformations, Speech
  and Layout Orientation submenus with the editor's ticks; a click outside the selection selects the word first.
  Checked with the pointer: the same items as AppKit's for a misspelled word, and a guess chosen replaces it.
  Translate shows the system's translation popover for the selection, through a text view of the shell's that draws
  nothing over the selected text, since only a text view offers it; Share… shows the share picker for the selected
  text; Substitutions' Replace Quotes, Replace Dashes, Add Links and Replace Text rewrite the selection with what the
  spelling checker finds of each, as `replaceQuotesInSelection:` and its siblings do, in one undo step. Shown
  unavailable: the vertical layout. A note made, changed or deleted in one window shows
  so in the profile's other windows (their stores, tab titles and editors of it), as the Mac app's windows share one
  store: checked live with two windows of the GPUI copy, a line typed in one showing in the other. The "…" menu and the
  delete sheet are the system's, unchecked against AppKit's in the harness.
- Easels (`BrowserEaselView`, `BrowserEaselEditor`). GPUI: a tab at `openarc://easel/<id>` loads no page; the canvas
  (`ui/easel_editor.rs`, `window/easels.rs`) fills its page's frame, cut to its corners, or its Split View pane.
  Easels are the Mac app's files, `Easels/<id>/easel.json` beside the session and their pictures in `images/`,
  read and written through the core's format (`easels.rs`), so both interfaces open the same drawings; the editor's
  geometry (palette colors, each font's sizes and line heights, corner and arrow-end drags, alignment guides, hit
  testing, new shapes, pen strokes, arrow heads) is the core's `easels::geometry`, which the Mac editor calls too.
  The canvas is 1000 Easel points wide, scaled to the view, scrolling 400 points past its last object. Tools in the
  bottom-left panel (Select, Image, Text, Circle, Rectangle, Arrow, Pen and their keys V, T, O, R, A, P; the
  pen's key shows while it is on) and the capture button; Share in the bottom-right one. Shapes dragged out or made
  by a click at 150 points, Shift keeping a square; arrows and pen strokes; text typed in place in the clean (the
  system face), hip (Inter), fancy (EB Garamond) and mono (Space Mono) fonts at five styles, the app's own font
  files loaded into GPUI's text system (a variable font takes each weight on its `wght` axis: GPUI patch 0014;
  New York and SF Mono stand in when the files are missing), centered unless body text. A text box keeps its frame
  as typed or resized and its text shrinks to fit, down to a quarter of its style's size; a larger or smaller style
  or another font fits the box to the text. While typing, ⌘B, ⌘I, ⌘U and ⇧⌘X turn bold, italic, underline and
  strikethrough on for the selection (off when all of it has them), ⌘K links it or removes its link (Link, Remove
  Link, Cancel); formats follow edits, ⌘-click or the object menu's Open <site> opens a link. "- " or "* " at a
  line's start becomes a bullet, Return continues a bulleted or numbered line and ends the list on an empty item.
  The list rules, the format ranges (UTF-16, as the document keeps them), web addresses and link card frames are
  the core's (`easels/text.rs`), which the Mac editor calls too. Pictures dropped, pasted or chosen with Image (at
  most 2400 pixels on their long side), page captures with their rounded frame, Live badge, and on hover their
  page's name and open arrow. A pasted web address becomes a link card that fills in from its page (`og:` tags
  read by the core, the picture at most 1200 pixels) within the step that inserted it: the picture across the top,
  then the site, the title and the summary; double-click or Open Page opens it in a new tab, Copy puts the address
  on the clipboard, Show Live Page (Play Video for a page that names one) shows the page in the canvas under a bar
  with its site and title that moves the card, in an engine page of the Space's profile, and Show as Card goes
  back. Selection with its outline and handles; Shift or ⌘ adds an object or takes it out, a drag over the empty
  canvas selects what its rectangle touches, ⌘A selects every object; several selected objects show outlines
  without handles, move together snapping as one, and arrows, Delete, Cut and Copy take them all in one step.
  Moving with dashed alignment guides (⌘ to skip them), corner resizing (Shift or a picture keeps the shape),
  arrow ends dragged, arrows and Shift-arrows moving by 1 and 10 points, Delete, Return to type, Escape; a pinch
  zooms the canvas from 1× to 4× around the pinch, scrolling both ways. The color picker over a selected shape and
  the text menu (+, Aa, −) beside selected text; the object menu (Open <site>, Show Live Page, Open Page, Copy
  Page Link, Update from the Page, Add or Edit Text Description… on a picture, Use as Easel Title, Bring to Front,
  Send to Back, Delete, Cut, Copy, Paste, Duplicate) and the canvas menu (Paste, Color Palette, Use Alignment
  Guides). A picture's text description (`altText`, the core's `easel_alt_text`: one paragraph, at most 1,000
  characters, empty removes it) is asked in the shell's name prompt (with the Mac app's explanation on Windows and
  Linux), and the canvas lists its pictures (by their description), texts, captures and link cards to AccessKit as
  the Mac app's canvas lists them to VoiceOver (`browser.easel.object.<id>`). Every change is one
  undo step (⌘Z, ⇧⌘Z; typing has its own while it lasts) and is saved at once. File ▸ New Easel, ⌃⇧E and the +
  menu pin a tab after the Space's last pinned tab with the title selected to type; the row takes the Easel's title
  and its symbol, a rename of the row renames the Easel; Window ▸ View Easels… opens the Library's Easels.
  `new-easel` 0.3 %, `easel-title-typed` 0.3 %, `easel-title-selected` 0.3 %, `easel-title-moved` 0.4 %,
  `easel-title-larger` 0.4 %, `easel-font-hip` 0.4 %, `easel-font-fancy` 0.4 %, `easel-font-mono` 0.5 %,
  `easel-font-clean` 0.4 %, `easel-title-typing` 0.4 %, `easel-list-typed` 0.4 %, `easel-list-ended` 0.4 %,
  `easel-word-selected` 0.5 %, `easel-bold`, `easel-italic`, `easel-underline` and `easel-struck` 0.5 % each
  (pointer: a background AppKit window takes no Command keys), `easel-typing-done` 0.4 %, `easel-tool` 0.3 %,
  `easel-rectangle` 0.3 %, `easel-rectangle-moved` 0.3 % (pointer), `easel-select-all` 0.4 % (pointer),
  `easel-nudged-all` 0.4 %, `easel-library` 0.5 %. An Easel of the run's own (`easel_fixture`, run only when
  named, as it adds a sidebar row) has each font, formatted text, a list, text shrunk to its frame, link cards with
  and without a picture and a live one: `easel-fixture` 1.3 %, `easel-fixture-all` 2.2 % (pointer; each outline
  off by a pixel), `easel-fixture-nudged` 2.2 %, `easel-fixture-cleared` 1.3 %, `easel-fixture-zoomed` 2.6 %
  (pointer: the same zoom and place; AppKit magnifies the live page's web view and keeps text wrapped as at 1×,
  where GPUI lays both out again at the zoomed size). Run again with the pointer on 2026-12-07 after the live pages
  were magnified: `easel-fixture` 1.8 %, `easel-fixture-zoomed` 2.8 %: the text sits one or two points off after
  the zoom. The magnified page's hole is ordered by where it shows, so the Share panel painted after it shows over
  it, and the page is cut to the canvas where it shows, not to its clip scaled with it (GPUI patch 0023,
  `NativeView::set_clips_where_shown`). Left in these: EB Garamond sets about 1.5 % narrower, a
  card's last summary line keeps a word less before its ellipsis, and text sits half a point higher.
  Comparing them found two AppKit bugs, fixed there: no tool showed selected until another was picked, and Escape
  out of typing left the canvas without the keyboard, so arrows and Delete did nothing. Share's menu draws the
  whole Easel into a picture off screen, as `BrowserEaselRenderer.image` does: 2000 pixels wide, down to 40 points past
  its last object and 300 points at least, in the window's appearance, through GPUI's renderer
  (`Window::render_element_to_image`, patch 0017) with the canvas's own drawing; Share via… shows the system's share
  picker for it under the Share panel, Save as Image… a save panel, Copy as Image puts it on the clipboard (the control
  file's `easel-picture` writes it; on Windows and Linux the three show unavailable). Share also has Share View-Only
  Link… (below, **Sharing**) and Export as Web Page…, and a Library card's menu Export as Web Page… and Export All
  Easels…: the save panel or the system's save dialog, then the core's `easels::export` writes the folder or ZIP off
  the main thread, with the app's faces (`ui/easel_export.rs`); the control file's `easel-export <folder>` and
  `easel-export-all <zip>` write them without the dialogs, and `easel-describe <id> <text>` sets a description. A live capture asks its page for a new
  picture of its part every 5 s while its Easel shows and the page is open in the window, as AppKit's `refreshLiveCapture`
  does, and the canvas draws it (the store tells views a picture was written again under its name): the fixture's
  Easel has a live capture of the Orange tab's page below its first screen, gray until the page is open, and the
  control file's `easel-picture` shows it orange 5 s after. The Easel's menus have steps at places in the window
  (pointer, run only when named): the row's (`easel-row-menu`), Share's (`easel-share-menu`), the canvas's
  (`easel-canvas-menu`) and each kind of object's (`easel-text-menu`, `easel-heading-menu`, `easel-title-menu`,
  `easel-link-menu`, `easel-card-menu`, `easel-live-menu`), played with the front allowed: all eight match AppKit's item
  for item. Web addresses dropped on the canvas from other apps or a page become link cards there, 20 points
  apart, as AppKit's `insertLinks` makes them (GPUI's link drops, patch 0019): `drop-url-easel` drags an address in
  from another app (`parity/dragsource.swift`, a window of the run's own that starts a real dragging session, pointer)
  and both make the same card, filled from its page, 1.4 % as `easel-fixture`. Not yet: the color picker, text menu, menus, ⌘K's prompt, link fetching and drops checked
  against AppKit in the harness (they need the pointer or the network). A pinch magnifies a live page as AppKit
  magnifies its web view: laid out at 1×, its view scaled by its layer (`NativeView::set_scale`); the color picker
  and the text menu are laid out at 1× and grow with the zoom, as on AppKit's magnified canvas. The tools show the
  system's tooltip, "Select (V)", through tooltip rectangles on the window's view (`set_tool_tips`), and their
  accessibility labels are the tools' titles. The Library's Easel cards draw in to 0.97 while pressed, on the press
  spring. With Command or Control, a key a layout types as no Latin character is read by its place on a US keyboard
  (GPUI's `parse_keystroke`, patch 0021), so ⌘B, ⌘I, ⌘U, ⇧⌘X and ⌘K and every other shortcut work on such layouts;
  layouts whose Command keys type Latin letters, as the system's Russian, were read so already. Checked by a unit
  test of the key table only: the person's layout is not switched for a check.
- Boosts (`BrowserBoostEditorViewController`, `BrowserChromeModel+Boosts`). GPUI: `boosts.rs` keeps them where the
  Mac app does and the core matches and scripts them; a site may keep several, each known by its identity
  (`BoostTarget`, as `BrowserBoostTarget`), and every Boost of the closest domain with one applies, in the order they
  were made. Edit Boost (View menu, the + menu) opens the editor on the page's first Boost or a new one, New Boost
  (the control file's `new-boost`) one more; the editor, zapping, Code, rename and delete work on one Boost and leave
  the site's others; the Library lists each with its switch. The colors go through the core's style script, so the
  Chrome engine paints them itself and pictures keep theirs (`<meta id="openarc-boost-colors">`, `boost-two`
  0.1–0.3 %). The site control center lists the site's Boosts a row each and has New Boost (see **The site control
  center** above), which makes a second Boost of a site as the control file's `new-boost` does.
- Picture in Picture. The Chrome engine's video window (`video_overlay_window_native_widget_mac.mm`) hides Chrome's
  controls and posts `OpenArcPictureInPictureStateDidChange` for the app to draw its own over the video
  (`BrowserPictureInPictureWindow`). GPUI (`ui/pip.rs`, `openarc-native`'s `pip`): a clear borderless window over the
  video window, its child, at its level, with the same continuous 6 pt corners and border: the site's host on top
  (no icon), Back to Tab, Minimize and Close spelled out by width; play, ten seconds either way, the tracks or a call's
  microphone, hang-up and camera; the seek bar, the time, mute and the level; Skip Ad. The controls fade (0.2 s) 3 s
  after the pointer stops while the video plays and hide the pointer; a drag moves the video window, rubber-banded
  past the screen's edges, and a fast release throws it into a corner on the same spring; its edges, a pinch and
  ⌘-scroll resize it, two fingers move it; a double click goes back to the tab. The button that closed the window
  decides whether the tab shows (`media::PictureInPictureExit`). Steps `pip-open` 1.4 % (the video window with its
  controls, a muted still video stopped at 0:05; title glyphs drift by AppKit's 0.1 pt kerning), `pip-back` 0.1 %.
  A pressed key shrinks to 0.95 about its middle (CSS ease, 0.3 s) while the pointer stays on it. With the real
  pointer, each copy in front in turn (`--pointer`): a drag, a throw into a corner and an edge resize leave the video
  window at the same frame in both, the idle fade hides the controls in both (`pip-idle` 0.0 %), a held key 3.5 %.
  After a drag the controls come back with the release and hide as the pointer leaves (`pip-dragged` 0.7 %); a resize
  lays them out for the new size at once and leaves them up after the pointer goes, as AppKit's tracking area, made
  again during the resize, does not see it leave (`pip-resized` 1.7 %). Each copy's video window now opens at a place of its own, a window's width and 40 pt apart
  (`OPENARC_PARITY_FLOATING_SLOT`, which `--parity-background` applies before the window shows, so it never jumps;
  without the run's display the harness still moves it after it opened) (`pip-open` 1.4 %). Faded controls stay laid
  out at no opacity and take presses, as AppKit's do, so assistive technology lists and presses them. An assistive
  press works a key alone, as a button's does, without a click through the window that would count as the pointer
  moving: `pip-faded` 3.4 % (Play pressed over accessibility, the controls stay in both as no pointer moved; the
  video's position differs, 0:01 against 0:25) and
  `pip-back` presses Back to Tab.
- Settings (`BrowserSettingsViewController`, `BrowserMaxSettingsViewController`): OpenArc ▸ Settings… (⌘,) opens
  `ui/settings/` over the browser window, its child, 900 × 660 pt. A sidebar at the left lists the panes under a search
  field that finds single settings (`settings/search.rs`): Accounts, General, Appearance, Tabs, Search, Links, Profiles,
  Passwords, Privacy, Max, Chat & Agents, Plugins, Shortcuts and Advanced. The pane's title is over its cards, with Back and
  Forward beside it. Settings that change how the window looks have a small drawing of the result
  (`settings/drawings.rs`). On Windows and Linux the window draws its own close button
  at the top right; Close Tab's and Close Window's keys close the window on every platform, but
  while a shortcut is being recorded. A switch redraws the browser windows too, which read many settings as they
  lay out (the bookmarks bar).
  Every setting reads and writes the AppKit interface's key in the app's defaults (`settings/prefs.rs` over
  `openarc-native`'s `settings`; on Windows and Linux the defaults live in `Preferences` beside the session), the core
  reads and writes link rules, site searches, content blocking, Max, site permissions and shortcut overrides, and the
  window redraws when the shell changes a setting elsewhere, and on coming forward. Strings come from the Mac app's
  `en.lproj/Localizable.strings` (`settings/strings.rs`; on Windows and Linux a `<key>.windows` or `<key>.linux` beside
  a text that names macOS or the Mac is read first: Appearance's "Follow Windows or always use one theme." and "Follow
  the system theme …", the welcome's import texts and the sync account's "this computer"), the command list from `BrowserKeyboardShortcuts.swift`
  (`script/gpui_shell/shortcut_catalog.py` writes `settings/shortcut_catalog.rs`). Steps `settings-<pane>`:
  Accounts 0.9 %, General 1.7 %, Profiles 1.5 %, Max 5.2 %, Links 1.4 %, Shortcuts 3.2 %, Icon 0.8 %, Advanced 1.5 %
  (measured on the earlier window with its panes in a row at the top; text rendering makes most of what remains; Max 3.1 % since its rows keep AppKit's
  heights). What the shell acts on at once: the search engine, Appearance (`set_app_appearance`), Adaptive Dark Mode,
  the content blocker and its allowed sites, Picture in Picture, haptics, Ask before moving to another profile,
  Restore windows, the download folder, the temporary tabs' lifetime (kept with the session), the Dock icon, agent
  access (the shell serves the agent socket), Warn Before Quitting (Quit OpenArc and ⌘Q ask in AppKit's sheet, "Quit
  OpenArc?" with Cancel and Quit, while tabs are open; checked in both copies, the sheets alike to 0.1 %, Cancel
  keeping the app), and:
  - In `profile-second`, create a second profile and check the Settings for picker in Settings → Profiles. Check
    search, suggestions, the app for new documents and the download folder separately.
  - Run `quit-download-*` with Warn Before Quitting off. The server sends `slow-download.bin` for a minute. Cancel
    should leave the download running.
  - In `hover-preview-site-controls`, check Hover Preview on Linear. The step needs network access. A pinned tab’s
    Show Hover Preview overrides this setting.
  - Run `profile-relaunch` and `profile-small-window` after `profile-second`. Check the profile button beside Open
    in. On Windows and Linux, switch Spaces with the wheel over the Space icons, Shift-wheel over the tab list or
    the side buttons over the sidebar.
  - **Sidebar Position** and View ▸ Move Sidebar to the Right or Left (`ToggleSidebarPosition`), also the welcome's
    choice: every window mirrors its layout from the sidebar's edge (`from_sidebar_edge`: the sidebar, its resize
    edge, the page, the Library, the hover sidebar, the loading bar, the prompts, the theme editor) and the header
    mirrors its row as AppKit's does. Steps `sidebar-right` 0.1 %, `sidebar-right-hidden` 0.0 %,
    `sidebar-right-shown` 0.1 %, `sidebar-left` 0.1 %. The Library keeps its inner layout on the right, as AppKit's.
  - **Theme**: `<config>/themes/<name>.json` read through the core (`ui/interface_theme.rs`), its colors over the
    chrome's for each appearance, role by role; Settings applies it at once, and the choice and the file are read
    again at most once a second as windows draw. Step `interface-theme` 0.4 % (run by name: it writes a theme into
    both copies' config folders). Its metrics and type size the sidebar's rows, gaps, corners, titles and the
    Space's title, its family sets the row titles where the system has it, its hidden parts take away the navigation
    buttons, the Spaces and the Library's buttons (their places kept), and a theme put in effect while a window is
    open sets that window's sidebar width and where the address shows (`ui/theme.rs` `row_height()` and the rest,
    `interface_theme::generation`). `interface-theme-layout` (Avenir Next at 15 pt × 1.1, 30 pt rows 2 pt apart,
    6 pt corners, three parts hidden) shows the same rows, gaps and titles in both (2026-12-10; AppKit's fix from the
    comparison: its Library box stayed with the Library button hidden). Its `icons` replace the symbols the shell
    draws in its buttons and sidebar rows where the system has the replacement (`theme::themed_symbol`, as
    `BrowserChromeTheme.symbol`): `interface-theme-icons` (the sidebar button, Reload and New Tab's plus drawn with
    other symbols) 0.2 % (2026-12-10).
  - **Boosts** on or off: every window's open pages restyle or reload at once, as an edit brings them along.
  - **Recorded shortcuts** (`ui/shortcut_overrides.rs`): the overrides bind over the shell's keys at launch and after
    each change, an overridden command losing its default keys, and the menus list the new ones; commands the shell
    does not do yet keep no keys. Steps `shortcut-old-key` 0.1 %, `shortcut-recorded` 0.0 %,
    `shortcut-recorded-back` 0.1 % (run by name, ⌃⌘S recorded for the sidebar in both copies). A key a menu item
    outside the shortcut list keeps is refused in both interfaces with that item's name, as the system's keys are:
    Format ▸ Font's ⌘B, ⌘I and ⌘U, the spelling items' ⌘: and ⌘;, and Enter Full Screen's ⌃⌘F. After the commands
    the list has Go to “Space” for each Space of the window in front, ⌃1 to ⌃4 on the first four by default, each
    rebindable and kept by the Space's id (`goToSpace:<id>` among the same overrides, the core's
    `space_shortcut_defaults`); the Spaces menu, the dock's tooltips and the keys follow them. Exit (⎋ by
    default, `performExit`, `window/exit.rs`) leaves the window's top layer: the command bar, find, a page's
    fullscreen, an expanded split pane. Over a page the website takes the first Escape and a second within half a
    second runs Exit (`core_escape_runs_exit`: AppKit's key monitor, the shell's `watch_page_escape` on the Mac;
    Windows and Linux see no Escape a page takes, so there Exit runs from the window's own elements and from another
    key given to it); the browser's text fields keep theirs. A modified Escape can be recorded for it. Open
    Extensions (⌘E) held: each further E while Command stays down opens the next pinned extension's popup, wrapping
    around (`core_extension_cycle_next`, Command let go or 1.5 s without a press ends it).
  - **Engine** (Settings ▸ General, `engines.rs`): the Engine pop-up offers the engines the bundle
    carries and writes AppKit's keys; a choice the running process cannot switch to (`engine::apply_preferred_engine`)
    asks to relaunch in a sheet with AppKit's text and buttons, and Relaunch Now starts the app again with the same
    arguments. With the Chrome engine the only Chromium engine, only a process launched on WebKit alone asks; the
    parity step that chose Chrome, then CEF (`settings-engine-relaunch`) is gone with CEF. The Interface pop-up is gone.
    A previously saved interface choice has no effect ([gpui-shell.md](gpui-shell.md)).
  - **Userscripts** (`userscripts.rs`): Chrome engine pages run `<config>/scripts/*.user.js` as each document
    starts, with the Boosts, as the Mac app's Chrome engine tabs do (`@noframes` in the main frame only, none in
    private pages; the folder is read again when a file changes). Step `userscript` 0.4 % (run by name).
  - **Accounts** (`ui/settings/accounts.rs`, `account.rs`): the server's sign-in methods, an emailed code's steps
    (Email Me a Code, the code, Send Again after the server's wait, Use a Different Email), the session in the app's
    `<bundle id>.sync` keychain item as `BrowserAuthSessionStore` keeps it, and the signed-in account: Sign Out, the
    Sync switch (pause, resume) with its status, Delete Account… with AppKit's alerts, and the shared links. The
    binding comes from the core's `CoreSyncService` over the profile's database; the panel reaches the server through
    `AccountServer` and the binding through `SyncBinding`. Continue with Apple, Google and GitHub open the server's
    start page for the provider in a small window; on the Mac's Chrome engine the shim hands over the address it ends
    at (`openarc-auth://callback?…`), the window closes and the code is exchanged (`/v1/auth/web/exchange`), as
    after an email code. Other engines show those buttons unavailable, and the shell uses its small window where
    the AppKit interface, when it is not the default browser, uses the system's authentication session. Step
    `accounts-signed-in` 1.6 %: both copies start again with a loopback stand-in for the account API
    (`AccountServer` in `parity.py`, email only, sync answering 503), sign in, pause sync, and sign out after.
  - **Sync** (`sync.rs`, `ui/sync.rs`): the core's `CoreSyncService` runs as the Mac app's `BrowserSyncService`
    runs it: pulls at sign-in and every 15 s while the app is in use, a push 0.75 s after a save, retries after 2 s
    doubling to 64 s, one worker for the core's jobs, server exchanges off the main thread over
    `openarc_native::request` (the Mac's URL loading, WinHTTP, libcurl). Before a step goes on the windows save what
    they were about to save, and a stored answer waits for a 0.3 s pause in input. A pulled session shows in every
    window of the profile; tabs with an open page keep what the page reports, and tabs another device made get
    their pages in the background. Boost edits go up as `BrowserBoostSyncBridge` sends them (the rules are the
    core's `boost_sync_edits`), and synced Boosts restyle open pages. Accounts shows Last synced with the locale's
    date. A copy started with `--no-activate` syncs in the background in both interfaces. Step `sync` 0.2 %
    (account 1.9 %, the device id and text rendering): `parity/sync_server.sh` starts OpenArc's own server
    (`Backend`) with an empty PostgreSQL and a mail sink on the Linux build host, reached through ssh; both copies
    sign in to one account with emailed codes, the AppKit copy makes a Space with a pinned page through its agent
    interface, and both show Accounts with Last synced, then the Space after starting again. Checked by hand the same
    way: a Space, a pinned tab and a Boost (Library switch) made in either copy show in the other. Expired Today
    tabs archive by themselves as in the Mac app (`ui/window/auto_archive.rs`): without an account the profile's
    first window looks every hour and as it comes forward, and archives the selected Space's Today tabs last shown
    longer ago than Settings' Temporary Tabs time, without an Undo step; with one the host gives the core's expiry
    sweeps the synced setting's time and the tabs the windows show (`expiry_scheduling_state`), and Settings shows
    the synced setting (Off or a time) in place of the local one. `auto-archive-ready`, `auto-archive` (with
    `--pointer`: Violet last shown long ago at 12 hours, gone from both once each copy comes forward, 0.1 %,
    2026-12-10). `script/test_shell_sync.sh` runs the session, storage, host and transport against the server
    (a window's moves, a save that fails, folders, the Archive, the expiry sweep, Boosts:
    [sync-protocol.md](sync-protocol.md#verification-against-the-server)). Left: the archive list does not refresh
    on a pull; the expiry sweep is not checked in a live copy. On Windows and Linux the session goes to the system's credential store through GPUI
    (`openarc-account://<bundle id>.sync/auth-session`), built there but not signed in live yet.

  Automatic updates reach the Mac app's updater at once (`ui/updates.rs`); the update channel and edition are read
  by it at launch only (its preferences store does not see the shell's writes). The Mac’s [Protected Video picker](protected-video.md) controls the native players and WebKit fallback.
  The split focus ring follows the appearance setting. Theme sharing publishes the current Space's color
  to the main page when enabled, excluding private windows. The shell also reads the Battery Saver,
  small-window, Peek and new-document preferences. On Mac, the browser shows a failed session save with
  Retry and Save a Copy while automatic retries continue. Chromium offers to save or fill addresses and cards
  in the main window, Peek and small windows. Card filling requires system confirmation.
  Export Data (Advanced) saves the front window's session where the person chooses as the Mac
  app's recovery export does (`OpenArc-session.json`, its `BrowserTabSessionSnapshot` shape, pretty-printed with
  sorted keys: the core's `session_recovery_json`, unit-tested against that shape). Checked live with the pointer (`export-data`, scrolled to the button and
  clicked): the shell's save panel opens on `OpenArc-session.json` in Documents and Save writes the front window's
  session there in the recovery export's shape (2026-12-10). On the Mac its save panel is a sheet on Settings, as
  AppKit's (`openarc_native::commands::save_panel_sheet`, titled Save a Copy…, JSON only); so are the other save and
  open panels AppKit shows as sheets: a note's Export as Markdown…, the Easel's Save as Image… and Add Image, a
  capture's Save… (the card and the copied note) and the welcome's Safari ZIP (its hint as the panel's message), all
  through `ui::dialogs::save_path` and `open_paths`, which keep GPUI's dialogs on Windows and Linux. Save Page As and
  the notes' import and export were sheets already; Bookmarks File (HTML) and the download folder stay modal panels,
  as in AppKit. `export-data-sheet` (background: cua-driver scrolls the pane, the button pressed over accessibility,
  the sheet cancelled) 0.1 % (2026-12-11). Left: web sign-in works on the
  Mac's Chrome engine and Ladybird only (see **Accounts** below); Update Now downloads enabled filter lists on the Mac and reloads them in running engines;
  Max's banner and feature pictures are drawn by the shim from `BrowserMaxSettingsViewController`'s and
  `BrowserMaxFeaturePicture`'s code; light mode is unchecked against AppKit. A field's text too long for it ends with
  an ellipsis while it is not being edited, as AppKit's borderless fields do (no step scrolls to one yet). A switch
  answers a press from assistive technology even scrolled out of view.
- Chat ([docs/chat.md](chat.md)). GPUI draws the panel and its inline pages on all three desktops
  (`window/chat_panel.rs`, `window/chat_view.rs`). The Mac bridge handles speech recognition and dictation
  settings. The measurements below predate the switch from a hosted native panel. The shell places it on the window's edge across from the sidebar, the window's height
  inside its insets, 400 pt wide (320–720 by its inner edge, a double click resets), slides it in from that edge
  fading in on the sidebar's curve (0.08 s), the page and its bars resizing throughout both slides. Hovering at that edge with
  Show Chat Button on previews the panel without resizing the page. View ▸ Show/Hide Chat (⌘B), File ▸ New Chat (⌘⇧O) and the panel's pencil (a new chat unless the
  panel's has no message yet), the message field taking the keyboard; its links open as tabs. The chats' browser
  socket is the shell's own agent service, answered as "Chat" without the consent question, whatever the agent
  setting; the sign-in page opens in a tab. Settings ▸ Chat & Agents: the agent's row and the account's (Install with its size, Remove, Sign in with ChatGPT, Cancel, Show Files, Sign Out), Show Chat
  Button and the dictation engine; the Chat button after the site controls in the sidebar's address row while it is
  on. Steps (from the menu items: ⌘B is Format ▸ Bold's too in AppKit's menus): `chat-show` 0.2 % and its curve
  63.6 ms in AppKit, 53.8 ms in GPUI from the first moving frame to the last; `chat-panel` 0.2 % (the same panel,
  asking to sign in); `chat-hide` 0.1 % (32.5 ms and 16.3 ms; AppKit's last frames move more of the window);
  `chat-hidden`, `chat-new`, `chat-new-hidden` 0.1 % (2026-12-08). `app-menus` lists Show Chat with ⌘B in GPUI, with
  no shortcut in AppKit, whose Format ▸ Bold keeps the key's display. The command bar offers Ask in Chat for a
  question while chats can run (`Suggestion::Ask`, the panel opening on a new chat with the words sent); the
  sidebar's + menu has New Chat after New Tab; the Chat button shows pressed (primary ink) while the panel shows, and
  sits at the site toolbar's far end when that toolbar is on; Settings adds Dictation Language (Automatic, then the
  person's languages as macOS names them) and the Whisper key in a secure field, kept in the copy's own keychain
  service; the sign-in tab closes once the person is back, the tab before it selected again. Signed out, the page keeps the
  keyboard, as the panel has no field to take it. Steps `chat-button`, `chat-button-pressed`, `chat-button-done`
  0.2 %, `chat-show`, `chat-panel`, `chat-hide` 0.1 % (2026-12-09). Windows and Linux run the shell's own chats
  (`chat/`, `window/chat_view.rs`, docs/chat.md › Windows and Linux) on the core's chat logic: the agent installed
  from pi's release for the platform, Sign in with ChatGPT through a tab and the loopback callback, the agent over the
  chat's socket with `openarc mcp` from the shell's executable, and a GPUI panel (header, install and sign-in steps,
  Markdown answers, step rows, question cards, the message field with model, reasoning and Fast, the Models list).
  `linux_check.py` and `windows_check.py` run the chat's steps (`chat-show` to `chat-hide`: installed from the
  release, OpenAI's sign-in page reached, the callback answered by `chat_stub.py`, a message the stand-in model
  answers by opening a page through `browser_open`, a question card); both pass through the answer on 2026-12-10. A page `show_html` shows sits in the conversation in a page of its
  own under its title and Open in Tab, as on the Mac (`chat-html`: Linux, Windows, and the Mac's GPUI panel with
  `OPENARC_GPUI_CHAT=1`, 2026-12-10); answers and messages select with the pointer and copy; the microphone button
  and Ctrl+Shift+D in the field dictate through Whisper with the key and language in Settings ▸ Chat & Agents
  (waveIn, PulseAudio), and say the key is missing before recording without one; on Windows a page the agent makes
  in the background no longer takes the keyboard from the field. Left: Ask in Chat sends only once the agent is
  signed in, which the copies are not; the check still shows the panel again before its next message. Dictation
  checked live on Linux without a microphone (2026-12-11): a PulseAudio server of the run's own whose default
  source is a null sink's monitor, a sentence from `espeak-ng` playing into the sink on a loop, the shell's
  `PULSE_SERVER` pointed at it and `OPENARC_CHAT_WHISPER_URL` at a local Whisper (faster-whisper `base.en`) that
  answers as OpenAI's endpoint does; Ctrl+Shift+D in the signed-in chat's field records (the bar counting), the
  second press sends 10.8 s of 16 kHz WAV with the stored key and the field shows the words heard ("Blue Page").
  This found the key read from the wrong place on Linux: its address took the runtime suffix from
  `std::env::args()`, which Chrome's title rewrite clobbers, so a copy said its key was missing. OpenAI's own
  Whisper is unchecked (no key the run may read; the person's is in a keychain item that asks before `security`
  reads it). Windows records through waveIn from the default capture device: without a microphone that takes
  installing a virtual audio driver, a change to the system, and a file standing in for the capture would skip
  waveIn, the only part of dictation Windows does not share with Linux, so it stays unchecked there.
- Settings ▸ Passwords (`configurePasswords`). GPUI (`settings/passwords.rs`, the store in `saved_logins.rs`): a tab
  of its own after Profiles, its intro, a profile picker with more than one profile (macOS; elsewhere every profile
  shares the credential store's sign-ins), the chosen profile's sign-ins, each with Copy and Edit as AppKit's rows
  (`passwordRow`). Each row shows its site's icon at 20 pt before the site and username, as `BrowserFaviconNSView`
  does (`favicons::address_icon`: the page's or its site's recorded icon, else the icon service's once it arrives,
  Settings drawn again then), or the globe in the secondary text's color. Copy and Edit first ask the person to prove
  it is them, once, until the tab is left or Settings closes; a refusal is not remembered. macOS asks for Touch ID or
  the Mac's password (`BrowserGPUIAuthentication.swift`, `OpenArcAuthentication`, the AppKit interface's own check);
  Windows for Windows Hello over the Settings window (`UserConsentVerifier`), or the account's password in the
  system's credential dialog where Hello is not set up (`CredUIPromptForWindowsCredentialsW`, checked with a network
  sign-in, three tries), as Chrome asks (`openarc-native/src/credentials_windows.rs`); Linux asks nothing, as Chrome
  there does not, and the Secret Service itself asks to unlock a locked keyring. Edit opens AppKit's editor
  (`presentPasswordEditor`): on macOS the same `NSAlert` as a sheet on Settings (`oa_settings_edit_login`: Username
  and Password beside their labels, Show Password, Save, Cancel and the destructive Delete, the password field with
  the keys first), elsewhere the shell's dialog with the username, the password hidden until Show Password is ticked
  and the same buttons. Save trims the username and saves as `BrowserPasswordStoring.update` does: an empty
  password, or a username another of the site's sign-ins has, saves nothing and says "A password for this username
  is already saved for this site." (a sheet on macOS, as AppKit's); a new username moves the password and removes the
  old sign-in. Delete takes the sign-in away. Where they live: on macOS AppKit's keychain items (one generic item per
  origin and username, a service per profile, the copies' own by their runtime suffix); on Windows and Linux the
  shell's own prompt's (`ui/password_prompt.rs`): Windows lists Credential Manager's generic credentials by the
  keys' prefix (`CredEnumerateW`, `zed:url=openarc-password:*`, a check's copy `openarc-password.runtime-<suffix>:*`);
  the Secret Service matches attributes only whole and the items carry their key and username alone, so Linux lists
  the default collection's items through oo7 (GPUI's own client, the same crate) and keeps those whose `url` starts
  with the prefix, reading attributes only, never a secret, and asking nothing. A renamed site's first sign-in keeps
  the site's key; a further one moves to its new username's key and the site's list of further usernames follows.
  `settings-passwords` lists three made-up sign-ins kept in the copies' own keychain services for the step alone, two
  on the fixture pages' site and one on a site without an icon: `settings-passwords` 0.8 % (2026-12-12; the site's
  icon is the one each profile recorded, teal or red). `settings-password-edit` presses Edit on the first row and
  captures the sheet, Cancel closing it; the copies take Touch ID as given (`OPENARC_PARITY_AUTHENTICATION=allow`,
  honoured only by Debug builds started with a runtime suffix). On Windows and Linux `checks.py`'s
  `settings-passwords-…` steps list the run's two kept sign-ins, copy one, rename the other with a new password typed
  into the editor, copy that, and delete it through the editor's Delete; Windows' copy keeps the password in the
  shell instead of on the person's clipboard (`OPENARC_PARITY_CLIPBOARD=off`). AppKit's Advanced pane read the
  dictation key from the person's own
  keychain item, which hung parity copies on a keychain prompt; the item is now per runtime suffix
  (`BrowserDictation.service`), and `settings-advanced` compares Advanced with Advanced again. Passwords on the
  WebKit and Ladybird engines: AppKit shows a page linking to Settings ▸ Passwords there
  (`openarc://password-manager/open-settings`); the GPUI shell runs on the Chrome engine
  (`BrowserGPUIShellMain`), where the
  engine's own password manager answers as in AppKit; its WebKit pages show the same page linking to Settings ▸
  Passwords. On macOS the shell's own save and fill prompt (`ui/password_prompt.rs`) keeps and reads the page's
  profile's sign-ins in AppKit's items too (`saved_logins::keep`, `site_sign_ins`), so this tab and the AppKit
  interface show what it saved; sign-ins it kept before in the keychain's internet passwords are still offered to
  fill. Left: Windows Hello and the credential dialog are unchecked live (they would ask on the person's screen).
- Import Data (`BrowserBookmarkImportSource`, `BrowserBookmarksHTMLImportPanel`): Settings ▸ Advanced lists every
  browser with a profile here, the core's list giving Zen, Orion, Opera GX and Yandex Browser, and Safari; each row
  opens the import with that browser chosen (`onboarding::open_import_from`), and the separate sidebar import row is
  gone, the import bringing Spaces itself; Bookmarks File (HTML) imports a bookmarks export from any browser into Imported
  Bookmarks and says how many came, in a sheet over Settings, its open panel titled as AppKit's. The welcome's import
  lists the same browsers and reads them through the core (Zen's Spaces, pinned tabs, folders and themes through its
  sidebar import); a tile reads its name and when it was used. The fixture home (`other_browsers`) adds each newer
  source's own layout: Opera GX's profile in its data folder, Yandex Browser's `Default`, a Zen profile with
  `places.sqlite` and `zen-sessions.jsonlz4`, and Orion's `favourites.plist` and `history`. Steps
  `onboarding-import` 2.0 % (all five tiles in the same order), `onboarding-import-opera-gx` 1.6 %, `-yandex` 1.6 %,
  `-zen` 1.6 % (its Space with a pinned tab), `-orion` 1.4 %, each with the same result line in both (Yandex and
  Orion bring one bookmark each, their other address already imported from Cra), `settings-advanced` 1.8 %
  (2026-12-09). Left: Bookmarks File (HTML) has no step, its modal open panel asking for the person's attention
  from a copy in the background.
- Both interfaces import Boosts, link rules, keyboard shortcuts, archived tabs, Developer Mode sites, and captures from
  Arc via `import::arc`, with JavaScript Boosts disabled on arrival. File ▸ Import Easel… and Settings ▸ Advanced ▸
  Exported Easels pin exported Easels in the current Space from a folder or ZIP on macOS, or from `easel.json` or ZIP
  on Windows and Linux. Point `OPENARC_IMPORT_HOME` at `Core/openarc-core/tests/fixtures/arc-profile` to check both Mac
  interfaces, or pass `import arc <home>` to GPUI. Debug copies read the stand-in from `.openarc-test-keychain/Arc Safe
  Storage`.
- The import of every browser but Safari offers Spaces and pinned tabs (`import::open_tabs`): a workspace of
  Vivaldi, Opera, Opera GX or Floorp, or a tab group of Orion, comes as a Space with all its tabs pinned and its named groups as folders; tabs
  pinned outside one go after the shown Space's own, another profile's into a Space of its name. The journey is
  `onboarding-import-brings-pinned-tabs-and-workspaces`.
- Asking again to be the default browser (`BrowserDefaultBrowserPrompter`): `ui/default_browser_prompt.rs`. A
  welcome closed without making OpenArc the default stores the stage `skipped` (`browser.defaultBrowserPrompt.stage`
  and `.since`, the AppKit interface's keys); a day later, over a browser window with the keyboard, an alert asks
  "Try OpenArc as your default browser for a week?" (Try for a Week, Not Now), and a week into the trial "Keep
  OpenArc as your default browser?" (Keep, Switch Back). Switch Back requires a single previous handler for both
  web schemes on macOS or all four web associations on Linux. The macOS trial leaves saved pages with their current
  viewers. Windows offers Default Apps… instead. Closing either
  question leaves the system settings alone. The core records the question as done before it appears. Settings ▸
  Accounts ▸ Default Browser ▸ "Ask again if OpenArc isn't the default" turns reminders off.
  The same checks (10 s after launch and every 5 minutes; AppKit: at launch, as the app comes forward and hourly, the
  system asked at most every 5 minutes) notice another browser taking OpenArc's place as the default
  (`hold_check`, the keys `browser.defaultBrowserPrompt.holdStage` and `.holdSince`): "Your default browser was
  changed" with Set OpenArc as default and No Thanks. Windows and Linux post it as a system notification with both
  buttons (tag `default-browser-lost`, heard in `site_notifications`; a click on the notice itself opens Settings ▸
  Accounts); the Mac shell asks over the browser window in front; AppKit posts a notification where macOS already
  lets OpenArc show them and asks over the window otherwise, never asking for the notification permission. A
  notice without an answer comes once more a day later. A copy started with `--no-activate` or a runtime suffix,
  and a Windows copy its installer did not register, neither track nor tell.
- About (`BrowserAboutView`): `ui/about.rs`, 440 × 420 pt under a transparent 32 pt title bar (on Windows and Linux
  under the system's title bar, with its close button), a quarter of the free
  height down the screen as `NSWindow.center` places it, the engine's version from the framework's Info.plist, the
  credits' links opening in a tab. Step `about` 4.1 % (the copies' names differ: "OpenArc Parity AppKit", "… GPUI").
- The first-run welcome and Import from Another Browser… (`BrowserOnboardingWindowController`): `ui/onboarding.rs`,
  at launch while `onboardingCompleted` is off and the session has a tab at most, or with `--show-onboarding`; the
  blue bookends (grain, the arch mark rasterized from its path, headlines set by AppKit in the rounded heavy face),
  the import step with the core's detected browsers, their icons and items, the sidebar's side, the default browser
  and the shortcuts. Steps `onboarding-welcome` 1.1 %, `-import` 2.2 %, `-look` 2.2 %, `-default` 0.6 %, `-done`
  0.8 %. The import (`ui/settings/import.rs`) brings what the AppKit interface's `importProfiles` does: Spaces
  with their pinned tabs, folders, themes and Favorites into the front window (`session/import.rs`, each other
  profile's into an OpenArc profile of its name), bookmarks into the engine's `Bookmarks` file, history beside the
  profile's own, passwords into this copy's keychain service, sign-ins through a page of their profile
  (`Network.setCookies`), extensions' store pages as tabs, and site searches. The step shows its progress line, a Try
  Again when nothing came, and grows for the result line. The parity copies read other browsers from a fixture home
  (`OPENARC_IMPORT_HOME`, written by `import_home`: Cra's sidebar and a profile with bookmarks, history and a site
  search). Steps `onboarding-import-run` 2.4 % (the same result line in both; `onboarding-import` is 2.8 % already)
  and `import-sidebar` 0.1 % (the imported Space; a page without an icon of its own shows its site's, or the icon
  service's, as AppKit's `BrowserFaviconCache` falls back). Safari's import asks for the ZIP Safari's File ▸ Export
  Browsing Data to File saves (Choose Safari Export…, then the file's name with Choose Another…) and reads its
  bookmarks, history and passwords through the core's `safari` reader; the file panel takes any file, where AppKit's
  takes ZIPs only. Settings opens it on Windows and Linux too, for an export made on another device; a Linux desktop
  without a file portal asks for the path (`dialogs::paths::choose`). Left: passwords and sign-ins are checked with unit tests
  only, as reading another browser's key asks the person (the parity step unticks them). A new step fades in over the one left in
  0.25 s, as AppKit's do (none with reduced motion).
- The task manager (`BrowserTaskManagerWindow`): Help ▸ Troubleshooting ▸ Open Task Manager opens
  `ui/task_manager.rs` with the app's processes (`openarc-native`'s `processes`: the kernel on macOS, `/proc` on
  Linux), refreshed every 1.5 s, and End Process. A renderer shows by its tabs' titles, sorted and joined as AppKit's
  `taskManagerPages` does, from the Chrome engine's `rendererProcessID` of each page in every window; other helpers
  by their process names. Step `task-manager` 7.4 %, nearly all of it the rows' numbers, which are each copy's own
  processes (the same tabs name the renderers in both). On Windows and Linux the engine's table tells each page's
  renderer too (`page_renderer_process_id`), so their renderers take their tabs' names (`renderer-names`).
- The mini players over the footer (`BrowserMiniPlayerNSView`): a page with sound in the background, a call or a
  video gets a row with its controls above the dock, and the list ends above it. GPUI: `window/mini_player.rs` over
  `media.rs` (the model's `BrowserTabMedia`: start order, Close until it plays again, two at most, calls first, no
  player for a video in Picture in Picture), the same geometry, fill and symbols; the tab's icon or a globe, previous
  and next track (disabled without the page's Media Session tracks), play or pause, the speaker; a call's microphone
  and camera. Hover grows it by the title row with Close and, for a video, Picture in Picture (0.2 s ease-in-out,
  0.17 s ease-out back), a long title scrolls 30 pt a second resting 1.5 s at each end, a 0.5 s press on the speaker
  opens the volume row; the pointer leaving the player while the speaker is held closes it, and the volume row stays
  shut. Paused media keeps its player (the engine reports `paused`). Leaving a tab whose video plays moves it to Picture in Picture (Settings'
  `pictureInPictureEnabled`), coming back takes it out, and the window's "back to tab" shows the tab. The Chrome
  engine's shim reports what a page plays (`didChangeMediaAudible:playing:paused:video:title:`), Picture in Picture
  and capture, and sends `controlMedia:`, `setMediaVolume:` and `setPictureInPicture:`; the engine itself is
  unchanged. `mini-player` 0.1 % (the Orange tab shown, the audio tab muted behind it), `mini-player-hover` 0.7 %
  (pointer: the title row grown; glyph edges of the title), `mini-player-back` 0.1 %. The volume slider is drawn as
  macOS draws a regular `NSSlider`, a 6 pt track and a 20 by 16 pt capsule knob, light gray in the dark appearance:
  `mini-player-volume` 0.4 % (pointer: a held press on the speaker of the muted tab), the slider alike pixel for
  pixel. In the app's own light appearance (View ▸ Appearance ▸ Light over the system's dark one) the player's fill is an
  even 221 gray and the slider's fill 8 gray, the knob white, as AppKit draws them there (`appearance-light` 0.4 % at rest,
  `mini-player-volume-light` 0.4 %, pointer, from 2.1 %). Left: the slider's empty part is unmeasured (only a drag moves it off full). On Windows
  and Linux the engine's layer reports the same (`media_changed` with the Media Session's title,
  `picture_in_picture_changed`, `capture_changed`) and takes the same controls (`page_control_media`,
  `page_set_media_volume`, `page_set_picture_in_picture`), so the players show there too (`mini-player`,
  `mini-player-paused`).
- The app menus and every shortcut of `BrowserKeyboardShortcuts` (the shortcut editor, non-Latin layouts through
  the physical-key monitor). GPUI: the menus list AppKit's items in its order with its shortcuts (`app-menus` reads
  both menu bars over accessibility: 0.0 %). What the shell does works:
  Hide, Hide Others, Show All, New Note and New Note in Split View, Close Window, Copy URL and Copy URL as Markdown, Stop Loading, Hide or Show Sidebar,
  Collapse or Expand Pinned Tabs, Enter Full Screen (⌃⌘F, set again after AppKit gives it Globe-F), Rename Space,
  each Space by its Go to Space shortcut, Unpin Tab, New Folder…, Duplicate Tab, Rename Tab, Reset Tab to Original URL, Next and
  Previous Tab (⌥⌘↓/↑ and ⇧⌘]/[ in the sidebar's order: `next-tab`, `previous-tab` 0.3 %), Collapse and Expand All
  Folders, Clear Today, Edit Theme…, Manage Spaces…, Open Library… (⇧⌘L), View Downloads… (⇧⌘J), View Media…,
  Minimize, Zoom and Bring All to Front with AppKit's own selectors (GPUI patch 0011), so
  AppKit adds its window items after Zoom as in the AppKit interface. The window takes the shown page's title, as the
  Window menu lists it. The other items work as the Mac app's do (`window/menu_commands.rs`, their state in
  `MenuExtras`): Set as Default Browser (ticked and dimmed once it is), Restore Last Closed Tab (⇧⌘T: Undo while the
  latest step closed tabs, else the newest tab closed into the Archive since launch), New Profile (Settings ▸ Profiles), Import and Export Notes, Share… (the
  system's picker; the Mac only), Capture Full Page (the page as tall as its content at its zoom, through DevTools, on
  the clipboard; the core makes the screenshot's parameters for both interfaces, and the AppKit interface now captures
  Chrome engine pages too, which it left out), Capture in Portrait Mode (also in the site menu: AppKit's dark card
  over the page's middle, its picture and hue slider drawn by the system as `BrowserPortraitCaptureView` draws them,
  the copy with the capture's sound and note, Escape or a click outside closing it; the card 3.8 % against AppKit's,
  its text's antialiasing and the page's picture at another window size, the slider and backdrop to the pixel), Save Page As (⇧⌘S: AppKit's panel with its Format popup, the engine saving), Print, Add Bookmark,
  Copy URL as Quote (the selection widened to words as a text fragment, published as a quote when signed in), Find
  Next and Previous (⌘G, ⇧⌘G, while the find bar has matches), Use Selection to Find (the page writes its selection to
  the find pasteboard), Jump to Selection, View ▸ Appearance (the app's own, ticked), Force Refresh, Clear Cookies
  and Clear Cache and Refresh, Open or Close Picture in Picture (for a tab with video), Cast (the engine's Cast
  dialog over the page; on Windows and Linux also a player's Cast… in the page menu), View Source, Developer Tools, Inspect Elements,
  JavaScript Console and Network Inspector (the Chrome engine's own panels), Allow JavaScript from Apple Events
  (the setting, ticked), Turn on or off Developer Mode for this site, Pin and Unpin Tab (⌘D), Reset all tabs in this
  Space, View History, View Archive… and Clear Archive… (the Library's Archive and AppKit's question), the
  Extensions menu with the enabled extensions, Add Extension… and Manage Extensions…, Stay On Top (ticked), and Help's
  Welcome, Getting Started, Essential Keyboard Shortcuts, Contact the Team, Report an Issue, Privacy Policy, Terms of
  Use, Reveal OpenArc Data, Copy OpenArc Info and Restore Data (AppKit's window over the profile's dated copies, its
  confirmation sheet, then a restart into the copy chosen; the shell keeps a copy a day and puts a chosen one in place
  before the profile's database opens, as the Mac app's `BrowserSessionSnapshots` does). Edit's Undo and Redo name and
  take back the person's tab actions as the Mac app's `BrowserTabUndoManager` does (`session/undo.rs`,
  `window/undo.rs`): a new tab closes again ("Undo New Tab…"), a closed one comes back where it was and out of the
  Archive ("Undo Archive Tab"), and moving, pinning ("Undo Pin Tab"), renaming, folders and Split View are put back,
  only what that edit changed, through the drop path with the core's arrangement rules; Clear's closes are one step.
  A page typed in after the latest step undoes its own typing first, as the Mac app's undo target routes it
  (`openarc_native::commands::watch_page_typing`). Checked side by side in both copies: the same titles after opening,
  closing, undoing and redoing a tab and after pinning one, and the same tabs in the same places. Edit's Undo, Redo, Delete, Paste and Match Style and its Spelling
  and Grammar, Substitutions, Transformations and Speech items carry AppKit's own selectors (`checkSpelling:`,
  `uppercaseWord:`, GPUI patch 0020), so a page's own view takes them as in the Mac app, and the shell's editors take
  them otherwise (`ui/text_services.rs`, see **Notes**); Format ▸ Font's Bold, Italic and Underline style the note, the
  Easel's text or the page's selection. A disabled item gets no action, so AppKit's validation cannot enable it again
  (patch 0020). The shortcut overrides reach every one of these commands. Writing Tools, which AppKit adds to the
  Edit menu by itself, moves right after Find each time the menus are set or AppKit adds it again
  (`openarc_native::place_writing_tools`), with no separator left doubled, so both Edit menus list the same items in
  the same order (`app-menus` 0.0 %). Check for Updates… is Sparkle's, through the Mac app the shell runs in
  (`ui/updates.rs`), and unavailable elsewhere. Record Trace… writes Chromium performance events locally on macOS.
  Left unavailable: Find and Replace (unavailable in the Mac app's browser windows too), and Add Add-on to WebKit Pages and
  its submenu (the shell's WebKit pages run no WebKit extensions). Open Page in WebKit (or in Chromium) keeps the
  other engine for the shown site and moves the tab. A copy in the
  background shows its items unavailable in GPUI, as GPUI enables an item only for its active window, so the
  harness compares titles, shortcuts and ticks.
- Accessibility labels and roles for every control. The controls the scenario uses have AppKit's identifiers, and
  the labels of the main window, its sidebar rows, header and footer, the command bar and Settings read as the AppKit
  interface's (compared element by element over accessibility in both copies): Hide and Show sidebar, Go back, Go
  forward, Reload this page (also while it shows Stop), View Library, each Space button by its Space's title, the
  window buttons (`browser.window.control.0`–`2`: Close Window, Minimize Window, Full Screen), the command bar's
  field (`browser.command.query`, Search or Enter URL...), the Easel's tools by their titles. A control's label is its
  AXDescription with no AXTitle, and an element without a subrole has none, as AppKit's controls give them (GPUI patch
  0022 over AccessKit's element class; the main window's buttons compared element by element). Roles, subroles and
  values follow AppKit's (GPUI patch 0024): Settings' switches are buttons with the switch subrole and a value of 1
  or 0, as `NSSwitch` reads; pop-up buttons give the chosen item's title as their value and the command bar's field
  its text; the window buttons have the close, minimize and full screen subroles; Settings' pane and the command
  bar's list are scroll areas (an element's role description, "scroll area", gives the role AccessKit lacks), the
  list a table whose rows hold a cell with the row's button, as AppKit's table reads. Help texts are given where
  AppKit's controls have a tooltip or help: the search menu's, a page row's address in the command bar, the Easel's
  tools ("Select (V)"), capture and Share buttons. While assistive technology reads the window, every Space's page
  is laid out beside the shown one, clipped by the sidebar, so the other Spaces' rows stay in the tree as AppKit's
  do. Compared with `ax dump` (`script/gpui_shell/parity/ax.swift`: role, subrole, value, title, description, help
  and ancestors of every identified element) in both copies, at rest, with the command bar open and in Settings ▸
  General. The command bar's rows are identified as AppKit names them, by kind, command, title, address and tab
  (`browser.command.suggestion.url||Open Passwords|openarc://password-manager/passwords|`; `command-bar-internal`
  lists the same nine identifiers in both). Left: a push button with a title (Update Now) gives it as its description where AppKit
  gives it as its title; the sidebar's lists are not scroll areas; AppKit's grouping views (`browser.window.chrome`,
  `browser.sidebar`, `browser.content`) have no GPUI counterpart.

## What GPUI gives and what it lacks

- **Animation.** GPUI has `with_animation` and `request_animation_frame`; the shell adds `ui/motion.rs`: the
  cubic-bezier curves and the spring of `BrowserNativeAnimation`, and `Animated` values that retarget from where
  they show, as AppKit's owners do. Layout geometry (rows moving, the sidebar sliding) animates through them, since
  GPUI lays out every frame.
- **Main thread.** AppKit moves rows, the pager, the page and the sidebar on the render server
  (`BrowserNativeFrameTransitions`), so a busy main thread does not stall them. GPUI draws on the main thread, which
  on the Chrome engine is Chrome's UI thread: a long task there drops frames (the sidebar's hide can stall about
  50 ms while Chromium resizes the page). A page view moves through its layer (`NativeView::set_offset`) instead.
- **Input latency.** In front, GPUI's curves start within a frame or two of AppKit's (**Where it stands**); the
  0.4–0.8 s a background copy can take is the idle system's pacing of a background process (**Limits of the loop
  now**).
- **Materials.** On the Mac the window blurs what lies behind it with the AppKit interface's material and tint
  while the blurred background setting is on (**Window**); Windows 11 shows Mica there (`platform::set_window_blur`),
  asks for it again when another program took it from the window, and draws the window solid when it goes a second
  time (`platform::window_blur_lost`, `windows_check.py --lost-backdrop`): the windows behind would show through,
  Linux has KWin blur behind it where the compositor offers that and draws it solid elsewhere. On the Mac, popovers
  show `NSPopover`'s material behind their card (`oa_native_popover_material`); Windows' context menus and popovers
  stand on the system's acrylic (`DWMSBT_TRANSIENTWINDOW`, `openarc_native::set_acrylic_backdrop`) as its own menus
  and flyouts do, and the other pop-ups keep solid fills. Windows rounds every pop-up window of the shell with its own 8-point corners (`DWMWCP_ROUND`) and the
  cards in them stay square (`platform::popup_card_corner`), so menus, dialogs, prompts and trays share one corner.
- **Icons.** On the Mac the chrome's symbols are SF Symbols drawn by AppKit at the size and weight the AppKit
  interface asks for (`ui/symbols.rs`); elsewhere the shell's own icons (`Desktop/openarc-shell/assets/icons`) stand
  in.
- **Font weights.** font-kit maps Core Text's weights to CSS ones through a curve that puts the system font's
  Medium at 530, and CSS matching then took Regular (400) for Medium (500): every medium text in the shell drew
  regular, about 3 % narrower than AppKit's. GPUI patch 0013 takes a face within half a step of the weight asked
  for first; the command bar's field and rows now measure as AppKit's to a pixel.
- **Text.** GPUI's text system with the system font (SF Pro on the Mac) matches metrics, not pixels; the parity
  check allows glyph-edge differences.
- **Menus and pop-ups.** App menus are GPUI's; context menus are the system's on the Mac (`MenuAnchor`, an `NSMenu`)
  and the shell's own on Windows and Linux (`ui/popup_menu.rs`): a pop-up window per menu and submenu over the browser
  window, drawn as the platform draws its menus (Windows 11: 32 pt rows, 4 pt rounded highlights in an 8 pt card,
  Segoe UI 14, shortcuts as Ctrl+Shift+C; GNOME: 30 pt rows, 6 pt highlights in a 12 pt card, shortcuts as
  Shift+Ctrl+C), nested items as submenus, the Mac's sharing services left out. The arrows, Home, End, Return,
  Space, Escape and a row's first letter choose; a click elsewhere or the app going to the background closes it.
  A page's menu comes from the Chrome engine there (`PageEvent::ContextMenu`, Chrome's own suppressed): Chrome's items
  for a link, a picture, a selection, a field (spelling guesses, edit commands) or the page, run through
  `PageEngine::context_command` (`window/page_menu.rs`). Alerts, prompts and confirmations (`ui/dialogs.rs`: what the
  Mac asks in `openarc_native`'s alerts and sheets, the pages' JavaScript dialogs, and GPUI's `Window::prompt`, such as
  the engine's Relaunch Now or Later) are a pop-up window over the window, as Windows 11's content dialog or GNOME's
  alert dialog, the window under it taking no clicks until it answers. Anything else over a page there (the command
  bar, find, prompts, tooltips) is a pop-up window of its own, or the page holder leaves it out (`over_pages`), as a
  page is a child window that covers GPUI's drawing. Checked on Linux (`linux_check.py`, Xvfb, the Chrome engine,
  2026-12-10): `page-menu` (Back, Forward, Reload, View Page Source, Inspect), `page-menu-chosen` (its first letter and
  Return open the page's source), `row-menu`, `dialog-confirm`, `-prompt`, `-answered` (a page's confirm and prompt,
  answered with Return), `app-dialog`, `-cancelled` (Clear Archive's question, Escape), `switcher-from-page` (Control
  held over a focused page shows the switcher over it) and `switcher-chosen` (its release shows the chosen tab); the
  system web view's pages pass the dialog steps on Linux and Windows too. On Windows (`windows_check.py`, 150 %) all
  21 of these steps pass in one run, `page-menu-chosen`, `row-menu` and `link-status` included, and the shell's log
  stays free of GPUI's "RefCell already borrowed" (GPUI patch 0031: activating a window from inside an update sent
  it its modifiers at once, and a dropped pop-up's window still took input; 2026-12-10). Without a compositor (Xvfb) the pop-ups' rounded corners show black.
- **Accessibility.** AccessKit with identifiers, roles and labels; the AppKit interface's identifiers are the
  contract.

## Chrome engine on Windows and Linux

Without CEF, 2026-12-11: the Chrome engine is the only Chromium engine and `openarc` starts it (gpui-shell.md). On the
engine rebuilt from plain Chromium 158.0.8127.108, `linux_check.py` passed 154 of 155 and `windows_check.py` 153 of
162; `--engine=webkit` (the system's web view beside the Chrome engine) passed 49 of 49 on Linux and 50 of 50 on
Windows. The failures were `chat-show` on both, which the full runs' engine switches caused (the keyboard stayed on
the old page's slot, so the window's actions reached nothing; fixed, `chat-show` and the chat steps after an engine
switch pass), the Korean IME steps (no Korean input method on the laptop), and `ladybird-handover-sign-in` on Windows
(fixed, below). A later full Windows run, with the taskbar identity and the hand-over fix, passed 160 of 162; only the
two Korean IME steps failed. The hand-over click: the check sends the press to Ladybird's page window, the press takes
the mouse capture, and Windows then sends the window a move to the real pointer's position without the button held,
which the page took for a drag of the pressed link (`dragstart`), so no click came. The Win32 host now drops a move
that lacks a button the window saw pressed and not released (`Ladybird/engine/windows/win32_surface.cpp`); a real
click, made where the real pointer is, never had it. Windows'
chat sign-in once got no answer from the run's stand-in (`chat-signed-in`); it passed on its own, and `chat-html`
once showed no page in the conversation there. A bundle without the Chrome engine runs the system's web view alone on
GPUI's own loop: WebKitGTK shows and switches to Ladybird on Linux; on Windows the development layout without its
`chrome-engine` folder now shows WebView2's pages in their slots and answers DevTools calls: `--engine=webkit` passed 47
of 50 there, with `switch-to-chromium` (no Chrome engine to switch to), `download` (the run looked in the development
layout's download folder; it passes pointed at the copy's) and `shortcut-from-page` failing. `shortcut-from-page` had
two causes. Without the Chrome engine WebView2 is the launch engine, and the window kept its shortcuts only from the
side engines and, on Windows, never from the launch engine, so WebView2's pages kept none; they do now (5 of 5 shortcut
steps there). Beside the Chrome engine the key was kept and the command bar opened, but the check's `real-input` gave
the front back to the window that had it (the person's browser) right after the key, and the command bar's pop-up
closes as its window leaves the front, as a click elsewhere closes it; `real-input` now leaves the shell in front until
the next step's `release_front` (`front-restore`). The main scenario presses Control-T from a Chrome engine page
(`page-shortcut`) and a Ladybird page (`ladybird-shortcut`) the same way: both open the command bar on Windows (GPUI's
message hook for the Chrome engine, the kept keys for Ladybird) and on Linux. Where Windows refuses the shell the front
even after the Alt press, `real-input` raises the window over the others without the focus and lets the click take
it, only where the point is the shell's own window; the hover (`link-status`) now waits, as the other real-pointer
steps do, for two minutes without input, the check's own included. Ladybird's printed PDF no longer opens in the
system's PDF viewer while the control file drives the shell: each full run had opened one in the person's browser on
the laptop, which took the front. The full run then passed 164 of 166 (only the two Korean IME steps fail) and
`--engine=webkit` 50 of 50 (2026-12-12). A full Linux run the same day passed 159 of 159 (Chrome engine and Ladybird)
and `--engine=webkit` 49 of 49. On the engine moved to Chromium 160.0.8195.19 (2026-12-12), `linux_check.py` passed
184 of 184 and `windows_check.py` 184 of 192: the two Korean IME steps and Ladybird's two drop steps (the drag did not
start), `page-shortcut`, `ladybird-shortcut` and `link-status`, which need the shell in front while a Windows Firewall
question (PickerHost) stayed over every window on the laptop, and `chat-html`, whose message did not reach the chat.
With the question answered, `page-shortcut` and `link-status` pass again. `chat-html`: hiding the chat gave the page
the keyboard, and Chrome 160 then activated the profile's hidden browser window, which kept the system's keyboard
focus, so neither the page nor the chat's field got what was typed after. The layer now watches the hidden windows'
activation on Windows and gives the keyboard back to the page that took it last (`embed_page.cc`,
`HiddenWindowActivationGuard`); `chat-html` and the chat steps after it pass. Each check launch with a fresh profile
also cost a failed sign-in in Windows' Security log: Chrome tries a blank password once per profile to learn whether
the account has one (`password_manager_util_win.cc`), and enough tries locked the account. `windows_check.ps1 start`
now writes what Chrome keeps after that check into a new profile's `Local State`, so Chrome skips it.
Chrome on Linux had kept its crash reports in `~/.config/chromium/Crash Reports`
whatever `--user-data-dir` said; `openarc` now passes `--breakpad-dump-location`, so they stay in the engine's profile
(`Chrome/Crash Reports`) and nothing is written outside OpenArc's folder. The shell's own shortcut labels (tooltips'
key caps, the floating and page menus, the small window's Open in, the welcome's tips, Ask on Page, the capture hint,
Settings ▸ Shortcuts) showed the Mac's glyphs on Windows and Linux; they read "Ctrl+Shift+O" there now, Ctrl, Alt, Shift
then the key (`ui/shortcut_text.rs`; Linux's page menus had written "Shift+Ctrl+C"), and the Mac's stay as they were.
The release scripts' local packages install and start: the .deb in a Debian container (the sandbox
setuid, the window on Xvfb, removed cleanly), the AppImage in clean `ubuntu:24.04` and `fedora:45` containers with
the libraries a desktop has (mounted through FUSE, run as a user with a fresh profile: the main window, the welcome and
a link's small window with its page drawn; Ctrl+Q quit with status 0, every process ended within seconds and the mount
went away; a second start kept the profile; on a bare system without those libraries it stops at the loader,
`libxkbcommon-x11.so.0`, as any AppImage that takes the system's libraries does), the .rpm in `fedora:45` (dnf resolved its requirements, the sandbox
setuid, the same start and quit, removed cleanly), the NSIS installer per user and silently on the laptop as a test app id
(the program has no console window now; uninstalled cleanly), and the windows in Chrome's process take OpenArc's icon
(checked on the development layout). The taskbar knows them as OpenArc's: the process and its windows take the app
id as their AppUserModelID, as the installer's Start menu shortcut does (gpui-shell.md). On a test install the
running windows showed on the shortcut's button, a window pinned to the taskbar stayed one button, and after quitting
a click on the pin started `openarc.exe`, which started the engine. A fresh installer (2026-12-11, test app id) installed silently, ran, and after its
crash handler was ended by force Chrome wrote `chrome-engine\debug.log` (crashpad's registration error, as after a
start that follows a forced quit); the silent uninstall then removed the install folder whole, with its Start menu
shortcut and registry keys. Ladybird's page notification, which GPUI posts as a toast under the app id, shows on screen
as a banner named after the app (test install, from a Ladybird page that asked and was allowed) and stays in the
notification center; an earlier capture had missed it. The banner carries OpenArc's icon: the shell names the PNG the
release puts beside the program (`share\icons\hicolor\256x256\apps\openarc.png`) in `GPUI_NOTIFICATION_ICON`, and
GPUI registers the app id with it as `IconUri` (GPUI patch 0038; test install, 2026-12-12). Windows reads no icon from
a path with forward slashes (the first try left the icon's place empty) and keeps the icon it first read for an app id
until its notification settings for the app go, so the uninstaller removes those (`Notifications\Settings\<app id>`)
with the registration. The Chrome engine's page notifications were Chrome's own popup in the screen's corner with
Chromium's product icon, under no app id: Chrome posts toasts only when its toast activator (`notification_helper.exe`,
a COM server for Chromium's toast activator CLSID) is registered and the Start menu shortcut carries that CLSID. On
Linux Chrome sent them to the desktop's notification server named after the product with Chromium's logo, or showed
the same popup without one. Now the engine hands sites' notifications to the shell (`notification-bridge.patch` puts
the layer's bridge, `embed_notifications.cc`, in place of the system's and the message center's; embedding table
version 11 adds `set_more_events` with `notification_shown` and `notification_closed`, and `notification_click` and
`notification_close` back; a shell without them leaves the notifications to Chrome's popups), and the shell posts
them with GPUI (`ui/site_notifications.rs`), as Ladybird's: on Windows a toast under the app id with the app's icon
and the site's icon in the logo's place, on Linux a desktop notification named OpenArc with the icon and desktop entry
`openarc` and the site's icon as its image (GPUI patch 0040). The site's host stands under the title, as on the Mac.
A click on one, or one of its buttons, shows the tab of the page that made it (or one on its site) and runs the
site's click handler; version 11's `page_activate` also hands the shell a page's `window.focus()`, which showed nothing
before. Left: a notification the person dismisses tells the site nothing (`onclose`), as GPUI reports no dismissal.
Steps `notify-page`, `-asked`, `-shown` (the shell posted it, the toast is in the app id's history on Windows, the
`Notify` call on the session bus carries OpenArc's name, icon, desktop entry and image on Linux, and no window of
Chrome's shows) and `-clicked` (the control file's `notification-click`, as the system reports a click: the page's tab
shows and its handler ran).

Every platform now holds a profile's pages as tabs of one hidden Chrome `Browser`, so Chrome's tab helpers attach.
On Windows and Linux `Chromium/engine/openarc/embed_page.cc` makes it with `CreateBrowserWindow` and never shows its
window (`page-dialogs.patch` keeps `BrowserView::Show`, `ShowInactive` and `Activate` from it, as a link opening a
tab would show it); each page's contents sit in a views widget that is a child window of the shell's page holder
(`hosted-pages.patch`), and Chrome's active tab follows the page shown or focused, as permission prompts need; a
page added to the hidden browser leaves the page in use active, and an extension's popup the shell shows never
becomes it. Embedding table version 9 (`openarc_embed.h`): version 6 added the download folder and the extension
calls (`embed_extensions.cc`); version 7 gives Windows and Linux what the Mac's layer reports and takes: the built-in
blocker's request filter (`embed_content_blocking.cc`) and each new document's scripts, what a page plays with its
media controls, the page's renderer process, element fullscreen (Escape in the page ends it), the link under the
pointer, a hand-over asked before every frame's navigation and redirect (sign-in callbacks, share links, app links)
and before a link opened elsewhere (a Shift-click opens Peek), the page's context menu and its alert, confirm and
prompt for the shell to draw (`embed-pages.patch`: Chrome's own would anchor to the hidden window), a modifier's
release, evaluate, Save Page, zoom, content settings and Reload past the cache. Pages count as OpenArc's to Chrome
(`g_is_page`) there too, so a page's popup becomes a tab and Developer Tools open in a window of their own.
Version 9 adds `page_devtools`, a DevTools protocol method sent to the page's own session (the agent's page commands,
the web app manifest's script). Version 8 hands the shell a page's beforeunload question (Chrome's app-modal dialog, `tab_modal_dialog_manager.cc`)
and its HTTP sign-in prompt (`login_handler_views.cc`, answered with `page_login_answer`; until the shell draws its
form, the prompt is cancelled), and prints through the system's print dialog (`page_print`, Chrome's basic printing:
Chrome's print preview is a dialog of the hidden window). Chrome on Linux asks the desktop portal for that dialog;
outside a desktop session (no XDG_CURRENT_DESKTOP, as on the check's bare X server) the portal can be on the bus with
no desktop to show it on and never answers, and the page waited for it, so there the shell starts Chrome without it
(`--disable-features=LinuxXdgPrintPortal`, `launch.rs`) and Chrome's own GTK dialog shows. On Windows 11 the dialog
is the system's own, which Explorer hosts (an `ApplicationFrameWindow` titled with the app's name, then "Print" in
the system's language). In Chrome's process on Linux Chrome rewrites its process
title over its arguments, so `std::env::args()` read one long string there (a copy's runtime suffix took the rest of
the line with it); the shell reads the arguments Chrome hands it at attach (`launch::args`).

Both platforms play the same scenario: `script/gpui_shell/checks.py`, the parity scenario's steps without the
pointer's and then the engine's own, through `linux_check.py` and `windows_check.py`. The engine's steps:
`hidden-browser` (Chrome's browser window exists and never shows), `extension-listed`, `extension-content` (the
smoke test extension's content script runs, and `chrome.tabs` lists the page among the browser's tabs),
`extension-pinned` and `extension-button` (pinned, as its menu's Pin does, the toolbar over the page shown, then a
real click on its toolbar button, through the system, opens the popup, which sees the page as the active tab),
`extension-popup-closed` (a click elsewhere in the window closes it, as on the Mac, whose popup panel closes on any
click in the app outside it and stays when the app goes to the background), `find-matches` (Chrome's
`FindTabHelper` counts the matches), `opener-child` (a page opened by `window.open` posts to its opener),
`permission-asked`, `-allowed`, `-asked-again`, `-blocked` (the shell's prompt; Allow and Block reach the page),
`password-save-asked`, `-saved`, `-fill-asked`, `-filled` (a sent sign-in is offered to keep, kept in the run's own
credential store, then offered and filled on the form), `password-other-…` and `password-both-offered` (a second
sign-in for the site is kept beside the first, both are offered, and the one chosen fills; a site's first sign-in
keeps its key, each further one is kept under the key and its username, which the preferences list),
`settings-passwords-listed`, `settings-password-copied`, `-edit-asked`, `-edited`, `-edited-copied`,
`-delete-asked`, `-deleted` and `settings-passwords-closed` (Settings ▸ Passwords lists both kept sign-ins, Copy gives
the first one's password, the editor renames the other with a new password typed into it, Copy gives that, and the
editor's Delete takes it away),
`download` (into the run's folder from Settings), `blocker` (an ad picture and a tracker fail and the lists' hiding
style hides an ad slot), `handover-sign-in` and `handover-app-link` (a sign-in callback and an app's link go to the
shell; the page stays), `fullscreen-in` and `fullscreen-escape` (the Fullscreen API takes the window and Escape in
the page gives it back), `media-playing`, `mini-player`, `mini-player-paused` (a tab playing off screen gets a mini
player whose button pauses it through the Media Session, its controls the shell's own icons), `renderer-names` (the task
manager's names), `beforeunload-asked`, `-stayed`, `-asked-again`, `-reloaded` (a reload asks in the shell's dialog;
Escape stays, Return reloads) and `sandbox`
(the renderers run sandboxed).

Checked live on Windows 11 (the laptop, `script/gpui_shell/windows_check.py`, 2026-12-08): 60 of 60 steps, the
engine rebuilt from this branch in the Linux engine's checkout ([gpui-shell.md](gpui-shell.md)). The run keeps to
its own data folder, download folder and sign-ins (`--runtime-suffix`), which it takes out of Windows' Credential
Manager at the end, and leaves no process. What it found and fixed: the embedding layer had no extension calls (the
list, actions and popups were the Mac's only), Chrome saved downloads to the user's Downloads whatever Settings said,
`--runtime-suffix` and `--load-extension` never reached Chrome (a copy's sign-ins would have gone to the person's),
an extension's popup made Chrome's blank tab the active one (permission prompts, `window.open` and sign-ins then
went nowhere), and `page-bridge.patch` called the Mac's renderer bridge on every platform (chrome.dll did not
link).

Checked live on Linux (WSL, Xvfb, `script/gpui_shell.sh linux-run -- --openarc-engine=chrome`, 2026-12-06):

- **Sandbox:** renderers run in their own user and PID namespaces with seccomp-bpf (`/proc/<pid>/status`
  `Seccomp: 2`), no `--no-sandbox`. Without passwordless sudo the setuid helper stays unprivileged and Chrome uses
  unprivileged user namespaces.
- **Pages a page opens:** `window.open` gives a tab whose `window.opener` is set; a `target=_blank` link gives one
  without, as Chrome's implied `noopener` does. Both become shell tabs with their contents.
- **Find in page:** Chrome's `FindTabHelper` finds and highlights; the shell's find bar shows in a pop-up window
  over the page (a page's X11 window covers anything the GPUI window draws there).
- **Downloads:** Chrome saves them (to the folder chosen in Settings, else Downloads in the home folder, which the
  shell tells the engine and follows, `set_download_directory`, as the Mac app's `setDownloadDirectory:`) and reports each to the shell (`download_updated`), which
  lists them in AppKit's tray above the Library button (`downloads.rs`: name, state, progress, Open and Show in
  Folder, Clear Finished). While one runs, the button shows a download arrow and a dot. The Library takes the
  sidebar's place as on the Mac (⇧⌘J on its Downloads, View Library, Manage Spaces; `linux_check.py`'s
  `library-closed`, `library-open` and `library-spaces`, 2026-12-07).
- **Permissions:** Chrome's requests come to the shell's own prompt (`permission_prompt.rs`, a pop-up over the page
  on Windows and Linux): Allow and Block reach the page (location allowed, notifications denied), and Chrome keeps
  the site's answer. The Mac's GPUI shell takes the same prompt from the macOS layer.
- **Extensions:** an unpacked extension's content script runs in the pages (`--load-extension`, which the shell hands
  Chrome), its action runs on the page in use and opens its popup in a window of the shell's, and
  `openarc://extensions` (or `chrome://extensions`) shows Chromium's page listing it: the shell loads `openarc://`
  addresses of Chromium's pages as those pages and shows `chrome://` ones under `openarc://`, through the Rust
  core's `chrome_engine_load_url` and `chrome_engine_display_url`, as the AppKit tabs do. Their toolbar buttons are
  the Mac's code (`window/extensions.rs`), unchecked here (below).
- **Passwords:** a sent sign-in comes to the shell's own prompt ("Save password for <site>?", Never, Not Now,
  Save; `password_prompt.rs`) and Chrome shows and keeps nothing. The shell keeps one sign-in per site in the
  system's credential store and offers it when a page shows a password form ("Sign in to <site>"), filling it in
  an isolated world as the macOS layer does. Checked live against oo7's Secret Service (`cargo install
  oo7-daemon`, on a session bus of its own with an isolated `XDG_DATA_HOME`, as WSL runs neither): Save keeps the
  sign-in, and the site's form later offers it and fills it. GPUI patch 0012 names each keyring item by its address
  instead of Zed's "zed-github-account".

Checked live on Linux the same day with the rebuilt engine (`script/gpui_shell/linux_check.py`, WSL, Xvfb): 60
of 60 steps, sign-ins kept in a Secret Service of the run's own (oo7-daemon on a private session bus, its login
keyring unlocked with the run's password), renderers under seccomp-bpf without `--no-sandbox`.

Checked live with the version 8 engines (2026-12-10, `linux_check.py` and `windows_check.py`, the new steps with the
ones before them and the dialog steps): all 26 pass on Linux and on Windows. A page's confirm and prompt answered in
the shell's dialog reach the page (`dialog-confirm`, `dialog-prompt`, `dialog-answered`): the layer first deleted its
view of the dialog before handing Chrome the answer, which Chrome's tab-modal dialog manager then dropped, so the page
stayed blocked. On Windows a page hidden behind another tab and shown again stayed blank and took no input (its view
had lost its windows); the layer now attaches the page to its view anew as it shows. The renderers' names reached the
check only for the first renderer on Windows, as the control file answers on one line. On Windows `fullscreen-in`
takes the person's screen for a moment (the window goes into full screen on the desktop the check runs in).

HTTP sign-in and printing, checked live on both (2026-12-10): the check's page server has a Basic sign-in endpoint
(`parity/pages/auth_server.py`, a test account for the run's loopback only). `http-auth-page` shows the shell's
Sign in form, a wrong pair asks again (`http-auth-wrong`) and the test account loads the page (`http-auth-right`).
`print-dialog` captures the system's print dialog (`print-dialog-system.png`: GTK's on Linux, Windows 11's own on
Windows), `print-cancelled` cancels it and the page loads its next address (`devtools-page`). Once the dialog closes
Chrome gives its page the keyboard; with no window manager on Xvfb nothing gives it back to the shell's window when
the check clicks there, so the Linux driver does, after Chrome is done.

Chrome's own dialogs belong to the shell's window (`dialogs-over-shell.patch`, [chrome-engine.md](chrome-engine.md)):
Chrome took the page's widget, a child window inside the shell's, for their parent. Checked live (2026-12-10): on
Linux the GTK print dialog is transient for the shell's top-level window (`WM_TRANSIENT_FOR`, which a window manager
places it over); on Windows 11 the print dialog shows centred over the shell's window, which takes no input until it
closes and takes it again after. On real window managers (2026-12-11, Xvfb, the Chrome engine): under KWin 5.24
Chrome's GTK print dialog and file chooser are transient for the shell's window and centred over it; under GNOME
Shell 42 (Mutter, `XDG_CURRENT_DESKTOP=GNOME`) Chrome shows both through the desktop portal (xdg-desktop-portal-gtk),
which makes them transient for the shell's window too, centred over it. The portal's print dialog is titled
"&Print…": Chromium passes its menu string `IDS_PRINT`, mnemonic and all, as the portal's title (upstream, in
`print_dialog_linux_portal.cc`; not changed here, it needs an engine rebuild). WSLg could not be checked: its
Weston restarts after a crash every two minutes (158 restarts since 2026-12-10 21:36 in `/mnt/wslg/stderr.log`),
so no X client connects to its display.

A page made for a background tab no longer takes the keyboard (`chat-field-kept`, `chat-field-cleared`, both
platforms): showing the current tab again, as such a page redraws it when the chat's agent opens one, focused the shown
page in GPUI, which focused its window in Chrome, and the chat's field lost what was typed next. The engine only
reported it. A tab shown anew still takes the keyboard; shown again, it leaves it with what has it.

The shell's pop-up cards on Windows (permission and password prompts, the downloads tray) are square, and Windows
rounds their windows (DWM, 8 points), as it rounds the command bar's: a 12-point card left the window's own light
background showing in each corner. `windows_check.ps1 shot` captures with `PrintWindow`, which draws DWM's frame
around a pop-up black and its corners square; `screen-shot` captures what the screen shows (the window raised for
a moment without the focus, only while the user is away), with the system's corners and shadow.

Also seen on Linux under Xvfb: Mesa's device-select Vulkan layer waits forever on WSLg's Wayland socket while GPUI
picks its GPU (`linux-run` sets `NODEVICE_SELECT=1`); without a compositor, tooltips and rounded pop-ups show black
corners.

Ubuntu 24.04 (Mesa 25.2) in a container without a GPU, with Xvfb run as root and the program as another user (as a
test of the .deb did it): the windows opened, laid out and drew, and the screen stayed black. From Mesa 24.2 the
software GL hands each frame to an X11 window through MIT-SHM, and Docker gives root no `CAP_IPC_OWNER`, so the X
server could not attach the program's segment ("Failed to attach to x11 shm"); Mesa 23 (Ubuntu 22.04) puts images
instead and was not affected, nor were Xvfb run as the same user or one with the capability. Mesa 25's software
Vulkan device presents there (Mesa 23's still shows nothing). The X11 client now checks at start whether the server
attaches a segment of the program's, and where it refuses, the software Vulkan device ranks above such a Mesa's
software GL (GPUI patch 0035); the .deb and .rpm recommend Mesa's Vulkan drivers. Checked in `ubuntu:24.04`
(root Xvfb: black before, drawn after, on Vulkan; same user: GL as before) and `ubuntu:22.04` (root Xvfb: GL, drawn).
Without Mesa's Vulkan drivers installed it stays black there.

## Agents, importing and downloads on Windows and Linux

What the Mac app does and the shell on Windows and Linux had left out or stubbed, now closed, and what is left.

- **Agents** ([agent-access.md](agent-access.md)): the shell serves the agent socket on every platform, not only on
  the Mac: Settings ▸ Chat & Agents ▸ Let agents control OpenArc opens it in the data folder (`agent.sock`, or
  `agent-<suffix>.sock` for a copy with `--runtime-suffix`), where the `openarc` program looks, through AF_UNIX on
  Windows too (`uds_windows`). The first request of a program asks in the shell's own dialog over the front browser
  window ("Let “…” use OpenArc?", Allow, Allow Once, Don't Allow; Escape is Don't Allow; unanswered for two minutes it
  is refused for now). The caller is named from the processes between the socket's client and the first process
  without a parent: Linux's `/proc`, Windows' process snapshot and image paths (`SIO_AF_UNIX_GETPEERPID` gives the
  client's process); the core reads Windows paths and their `.exe`, and Windows' shells and consoles count as runners.
  The agent's pill shows over the page (its place left out of the page holder). `linux_check.py` and
  `windows_check.py` play `agent-off` (nothing answers while the switch is off), `agent-asked`, `agent-allowed`
  (Return allows; `openarc tabs` then lists the window's tabs), `agent-opened` (`openarc open`, `select`, then an
  action that shows the pill, pictured as `agent-pill`) and `agent-off-again`.
  On all three platforms `agent-heading` checks that the sidebar laid out the Agents heading,
  and `agent-handoff` that it disappeared when the session gave up its last tab. The control file's `pref-flag` turns
  the switch (2026-12-12: all pass on both). Windows' PowerShell waits for `openarc.exe`, a desktop program, and
  takes what it prints only through a pipe (`… | Out-String`), as the check runs it. The page commands (`snapshot`,
  `click`, `fill`, `type`, `scroll`, `screenshot` and the rest) send DevTools methods to the page; on the Chrome
  engine on Windows and Linux they go through the embedding table's `page_devtools` (version 9: a protocol session of
  the page's own `DevToolsAgentHost`, `Chromium/engine/openarc/embed_page_session.cc`, as the macOS layer's
  `page_session.mm`); before it every one answered nothing there. The shell takes version 8 and 9 tables and answers
  nothing for DevTools from a version 8 engine. Steps `agent-input-page`, `agent-snapshot` (an outline with the
  field's ref), `agent-filled` (filled by its ref), `agent-scrolled` and `agent-screenshot`, all of them passing on
  Linux and Windows with the 160 engines carrying version 9 (2026-12-12). The pill's rounded corners
  show the window's own background in its square hole in the page holder, as the other pills over pages do.
- **Importing from another browser**: the import looked for every browser under `~/Library/Application Support` on
  every system, so on Windows and Linux Settings ▸ Advanced ▸ Import Data and the welcome found nothing. The core now
  knows each system's folders (`CoreImportSource::data_directory_on`): Windows' `%LOCALAPPDATA%` (Chrome, Edge,
  Brave, Vivaldi, Yandex, Chromium, Helium, Comet under `…\User Data`) and `%APPDATA%` beside it (Opera, Opera GX,
  Firefox, Zen, LibreWolf, Floorp, Waterfox), Linux's `$XDG_CONFIG_HOME` (`google-chrome`, `microsoft-edge`,
  `BraveSoftware/Brave-Browser`, `opera`, `vivaldi`, `chromium`, …) and the Firefox family's hidden folders in the
  home; Arc for Windows is read from its Store package (`Packages\TheBrowserCompany.Arc_*\LocalCache\Local\Arc`),
  its Spaces from the `StorableSidebar.json` beside its `User Data`. The control file's `import <browser> [home]` and
  `import-result` run the welcome's import on a home of fixtures: `import-chrome` (a Chrome profile's bookmark, both
  systems) and `import-arc` (an Arc Space with a pinned tab in a folder and a Favorite, Windows).
  Checked again on 2026-12-28 with each browser's current build. Chromium 162 writes a profile's bookmarks only sealed
  (`EncryptedBookmarks2`), so the import takes the browser's key for them where no plain file is left, and says so when
  they stay locked. It also reads the bookmarks and passwords of the account a browser is signed in to
  (`AccountBookmarks`, `Login Data For Account`), Opera's own folders (`custom_root`) and Yandex Browser's own password
  store (`import/yandex_logins.rs`). Windows lets nobody read the cookies of a running Chromium browser: the result
  then asks to quit it and import again. Only extensions the person added from the Chrome Web Store open their pages,
  not those that come with the browser.
  Packaged browsers count too: Microsoft Store versions on Windows (Firefox, LibreWolf, Dia) and Flatpak and snap ones
  on Linux; a browser installed both ways lists its second profile with " (Flatpak)", " (snap)" or " (Microsoft
  Store)" after its name. OpenArc's own Flatpak may read those folders. A Space whose browser profile is not on this
  computer (synced, never opened here) comes with the main profile.
- **Downloads**: Copy File, Copy Image and Move to Trash of a download (the Library's rows and the tray's) work on
  Windows and Linux: a picture goes on the clipboard as a PNG image, another file on Windows as Explorer's Copy puts
  it (`CF_HDROP`); Windows' Delete sends the file to the Recycle Bin (`SHFileOperationW` with undo), Linux's Move to
  Trash puts it in the home's trash of the freedesktop.org specification with its `.trashinfo` (unit tests).
  Copy File of a file that is no picture stays unavailable on Linux, whose clipboard here takes text and images only.
- **Installing a site as an app** (File ▸ Install Current Site as App): Windows and Linux read the page's manifest
  as the Mac does (through `page_devtools`), ask for the name in the shell's dialog and install the app as a folder
  in the data folder's `Web Apps` (`<name>.webapp/Contents/Info.plist` with the keys a Mac app's bundle records, the
  icon as PNG and ICO; `web_apps::install::install_folder`), with a launcher the system lists
  (`openarc_native::web_app_launcher`): a Start menu shortcut in `OpenArc Apps` whose AppUserModelID is the app's own
  (`OpenArc.WebApp.<id>`), or a desktop entry in the user's applications whose `StartupWMClass` is the app's window
  class (`openarc-webapp-<id>`), `TryExec` hiding it once the program is gone. The launcher starts the program with
  `--web-app-bundle=<folder>`; the program then runs a Chrome of its own on the app's own data (`Web App Data/<id>`
  beside the browser's, as the Mac app's runtime suffix keeps it apart), whose windows take the app's
  AppUserModelID, relaunch command and icon. The app's Uninstall sends its folder to the Trash or Recycle Bin and
  removes its launcher; App Info shows in the shell's dialog; Open in Browser hands the address to the browser on
  its own data. The Windows uninstaller removes the apps' shortcuts with the browser. Steps `webapp-page`,
  `-asked`, `-installed` (the folder, the launcher, the app's own window), `-removed` (the control file's
  `web-app-remove`, which takes both away): all pass on Linux and Windows (2026-12-12). `windows_check.ps1`'s
  scheduled task split a window title with a space into two arguments, so `wire_text` sends such a title as base64;
  `OPENARC_WINDOWS_CHECK_DATA` names another data folder for a run when a scanner holds a file of the usual one. The
  app's window on Xvfb has no title bar: no window manager draws one there.
- **Incognito and a profile per Space** on the Chrome engine: embedding table version 10 adds
  `page_create_in_profile` (a profile folder, loaded if Chrome has not yet, or its off-the-record profile, whose
  hidden window closes with its last page, as the macOS layer does). Steps `profile-storage-*`, `incognito-*`
  (an incognito window reads none of the profile's site data, nor a second one the first's) and `profile-space*`
  (a Space moved to another profile loads its pages there with none of the window profile's data): all pass on
  Linux and Windows (2026-12-12).
- **Easel Save as Image… and Copy as Image** on Windows and Linux: GPUI patch 0039 renders a scene into a texture of
  its own with the window's DirectX or wgpu (X11) renderer and reads it back, as patch 0017 does with Metal. Steps
  `easel-new`, `easel-picture` (a PNG of the Easel): pass on Linux and Windows.
- **Share on Windows**: File ▸ Share…, the control center's Share and an Easel's Share via… show the system's share
  window (`DataTransferManager`, `openarc_native::share_windows`): a page as a web link, an Easel as a picture.
  Checked live once on the development layout (2026-12-12): with the shell's window in front, File ▸ Share… showed
  "Share link" with the page's address, the person's contacts and the share targets; from the background it shows
  nothing. In its header the app's icon is a stray glyph on the development layout, which has no packaged icon. Linux
  has no share picker; the items stay unavailable there.
- **Account sign-in on Windows**: with Ladybird or the system's web view as the active engine the provider's page
  opens in a tab, as on the Mac and Linux, instead of a small window those engines do not open.
- **Typing with an input method into pages** on the Chrome engine: Chrome's page window has the keyboard and takes
  the system's input method itself (Windows' text services, Linux's GTK input method module), so the composition
  shows as the page's marked text and its candidates go to the caret. `checks.py`'s `input_method_steps`
  (`engine-ime.html`, whose title follows the field's composition events): DevTools' `Input.imeSetComposition` and
  `Input.insertText` (Chrome's own path from a composition to the page), then on Linux ibus's pinyin typed 你好
  marked and committed with Space, ibus told the caret's place inside the field (`ime-pinyin-composing`, from the
  run's own ibus bus), and on Windows the emoji panel opened at the caret inserting its emoji (`ime-emoji-panel`, its
  picture with the panel beside the field). On Linux the check gives Chrome the run's own ibus address
  (`IBUS_ADDRESS`): with a stale address file for the display, GTK's ibus module found no ibus and Chrome typed plain
  letters, in a plain Chrome too. Ladybird's Windows host takes a check's composition through a test hook
  (`WM_COPYDATA` with `OPENARC_LADYBIRD_TEST_INPUT=1`, `windows_check.ps1 ime-inject`), the path from the window's
  composition to the page's marked text, where no Korean input method is installed (`ladybird-ime-injected-*`). Steps
  pass on Linux and Windows (2026-12-12).
- **Capture…** (part of a page) on Windows and Linux: the overlay and the card are pop-ups the browser window owns over
  the page (`area_capture.rs`'s `open_over_page`, opaque there since they show the page's picture), and the Chrome
  engine pictures the page and its part through DevTools' `Page.getLayoutMetrics` and `Page.captureScreenshot`
  (`EmbeddedChromeEngine::capture_preview`, `capture_region`, at device pixels). A click in the browser window takes
  the overlay away as a click beside it does on the Mac. The Send To menu has Save to Library, Copy, Save…, Retake
  and New Easel (no Messages or Preview there); Capture in Portrait Mode stays the Mac's (AppKit draws its pictures).
  Steps `capture-*` (the gray page with the hint, a part dragged out on Linux and outlined through the control file's
  `capture-outline` on Windows, the card with the part where it was outlined, its PNG, Save to Library, Escape):
  pass on Linux and Windows (2026-12-12). Every pop-up a window owns on Windows (`place_owned_popup`) now lands at its
  point: the invisible resize border at its sides put each one 11 pixels (150 %) right of it.
- **Picture in Picture's own controls** on Windows and Linux, as on the Mac: Chrome's video window hides its own and
  the shell's `ui/pip.rs` draws them over it (embedding table version 12, [picture-in-picture.md](picture-in-picture.md)):
  the site's host, Back to Tab, Minimize and Close, play, ten seconds either way, the seek bar, the time, mute and the
  level, with the same fade, drag, throw, edge resize and Back to Tab; the controls' pop-up follows the video window
  each frame. Steps `pip-controls-*` (the controls attached over the window, play, pause, ten seconds on, a move past
  the screen's corner kept inside it, Back to Tab closing the window).

Left on Windows and Linux, most valuable first: imported passwords and Chromium's sealed cookies
(Windows' DPAPI key and `v10`, Linux's `v10`/`v11` keys, and a password store the import writes into); the Windows
share window checked live; Open Page in WebKit and the engine per site (the preferences
file has no dictionaries off the Mac); Wayland; the calling app's icon in the agent's pill; sound effects; file-type icons, Quick Look and
"Open in <app>" in the downloads tray.

## The system's web view on Windows and Linux

WebView2 (Windows) and WebKitGTK (Linux) take the WebKit engine's place there
([engine-switching.md](engine-switching.md#windows-and-linux-the-systems-web-view) has its shape and what it lacks).
`windows_check.py --engine=webkit` and `linux_check.py --engine=webkit` play `checks.webview_scenario` on it, beside
the Chromium engine the shell launched on: every tab on the web view at launch, a page, find with its count, a page a
page opens keeping its opener, the shell's location prompt answering the page, a download into the run's folder,
the shell's dialogs (confirm, then prompt) and context menu, the built-in blocker, and a live switch to the
Chromium engine and back. Since the second round also a site's Boost in the page and in a frame of another site,
the window's shortcuts from a page, an `openarc://` page, `view-source:`, zoom, the DevTools methods the agent
sends (`page-devtools`: evaluate, screenshot, history, typing), what a page plays and its mini player, Picture in
Picture, print, the docked developer tools and a secure page's certificates.

Second round, 2026-12-10 evening: Linux 43 of 49, Windows 43 of 49. Linux passes the Boosts (page and frame),
`openarc://`, view-source, zoom, the DevTools methods, Picture in Picture (the page in its small window), print
(GTK's dialog, the shell answering while it shows) and the docked Web Inspector opening and closing. What failed
and why: WSL's GStreamer has no sound output under Xvfb, so the test tone starts late and the mini player does not
see it paused (`media-playing`, `mini-player-paused`); after the docked inspector closes, the page takes the
keyboard back as the location bar opens, so the next typed address and Escape reach the page under Xvfb, which has
no window manager (`certificate-page`, `certificates`, `page-menu-closed`; not yet understood). The run found: the
WebKitGTK layer's callbacks out of order (frame navigations went to the Picture in Picture callback), pages a page
opens sharing their opener's user content manager (their scripts and messages went to the opener), a page shown at
the screen's corner when its holder was not yet known to the X server, WebKit's modal print dialog holding the
shell's loop, `openarc://` pages not served on Windows and Linux, and Escape (bound only while a row is renamed)
kept from every page on Linux. Windows passes the Boost in the page (the script's run mark now names it by its
text: the last navigation's scripts, not yet removed, marked a new one as run), media and the mini player,
print, the docked DevTools opening and closing, `openarc://`, zoom and the DevTools methods. Open there:
navigating from the Boost's page (127.0.0.1) to the frame page hangs before it commits (`boost-in-frame`); the
check's Control-T goes to the shell's window, not through the page (`shortcut-from-page`); WebView2 loads a
`view-source:` address's page itself (`view-source`); `requestPictureInPicture` through DevTools does not start
Picture in Picture (`pip-in`); the mini player loses the paused page (`mini-player-paused`); and DevTools'
`Network.getCertificate` gives no chain (`certificates`). The first run of this round also crashed the shell: the
docked tools' window lookup read titles with `GetWindowTextW`, which sends `WM_GETTEXT` to the process's own
windows while GPUI is borrowed (fixed in `openarc-native`, c1a2e85c).

Third round, 2026-12-10 night: Linux 49 of 49, Windows 48 of 50 (the Windows run has one step more,
`webview-extension`). Fixed on the way: the media observer dropped every paused element outside the document, so
audio a page made with `new Audio()` lost its mini player when paused (`mini-player-paused` on both; the Mac's WebKit
pages had the same observer and the same fix); a video in Picture in Picture now counts as media that can resume, so
the tab keeps its Picture in Picture state after the page pauses it (`pip-in`: WebView2's `requestPictureInPicture`
did start, the tab's state was lost); WebView2 reports a source view at the page's own address, which the layer now
hands the shell as the `view-source:` address (`view-source`); the network domain's `getCertificate` gives WebView2
no chain, so the chain comes from the security domain's visible security state, turned on again as each navigation
completes since the page's own DevTools turn it off (`certificates`); a WebView2 page's keys go to WebView2's process,
where GPUI's hook never sees them, so the window now keeps its shortcuts for those pages as for Linux's, and the
check presses them with the system's pointer and keyboard (`real-input`), as posted keys only reach the shell's
window (`shortcut-from-page`); WebKitGTK opened the Web Inspector attached inside the page when it opened before the
call to detach it took, and the layer now detaches it once attached (Linux `devtools`). The Linux run points
WebKitGTK's GStreamer at no sound server: it had played into WSLg's server on the laptop, late, so `media-playing`
missed it; into GStreamer's stand-in sink the tone starts in time and silently. The profile's extensions run on
WebView2's pages: the smoke test extension, given through the library of extensions for system web view pages (a
the Chrome engine's profile folder), answers from its content script with the tabs its service worker
sees ("Extension tabs 8 self"). Open on Windows: navigating from the Boost's page (127.0.0.1) to the frame page
sometimes takes longer than the step waits (`boost-in-frame`; it commits, then its document shows only seconds
later, in 3 of 5 runs); once it shows, the Boost reaches the frame ("Frame rgb(1, 2, 3)"). Linux's earlier
`certificate-page`, `certificates` and `page-menu-closed` failures (the keyboard back with the page after the
inspector closed) did not come back in the final run, with the inspector docked again; why the keyboard went
back to the page then is not understood.

Fourth round, 2026-12-11 night: Windows 49 of 50, Linux 46 of 49. Fixed: `boost-in-frame` on Windows. The shell moved
the keyboard to the page right after starting a navigation; when the navigation went to another site, WebView2 then
held it before it committed (the document was fetched, its frame never asked for, DevTools calls unanswered) until the
system's input reached the window, so the frame page showed only after the next step's click. The focus asked for
while a page navigates now waits for the navigation's content (3 of 3 runs of the scenario's steps up to it failed
before, 5 of 5 passed after). The docked inspector's console showed "Attempting to change value of a readonly
property": a page another page opened shares its opener's user content manager, which held each page's media
observer, so the observer ran twice in each document; the manager now holds each script for every frame once, and
the observer leaves a document that already has it. The Mac's WebKit pages did not run it twice, but a page another
page opened kept its opener's controller there, so the opener's next documents ran the new page's observer and its
messages went to the new page; it gets a controller of its own now. After WSL restarted, WebKitGTK's inspector opened
on WSLg's Wayland compositor, whose first round trip never returned (no tools window, Linux `devtools`): the layer
points WebKit's processes at the X server. The checks make no sound: the Linux check points every engine at no
sound server, and on Windows Chrome and WebView2 get `--disable-audio-output`, which plays into a stand-in
output stream that still measures the page's sound (the audio, media and mini player steps pass on both engines).
Open: Linux's `certificate-page`, `certificates` and `page-menu-closed` failed again (the keyboard back with the page
after the inspector closed; see the third round), and Windows' `certificates` gave no chain once (example.com).

Fifth round, 2026-12-11 night. Linux's `certificate-page`, `certificates` and `page-menu-closed` were the check's own
Escape, not the inspector: the print step closed GTK's print dialog with `xdotool key --window`, which presses the key
through the X server's keyboard while the window has the focus and sends the release to the window as an event once
the press closed the dialog. The server then held Escape down and repeated it, about 450 times a run, into whichever
window had the keyboard: the location bar the next step opened closed at once (the shell gave the page the keyboard
back, so the typed address went into the page), and a later Escape came as a repeat that left the page's menu open. A
focus trace (every change of the X input focus, 2 ms apart) showed the location bar's window getting the keyboard and
the shell's and the page's windows taking it back 20 and 40 ms later; the docked inspector never had it. The check now
gives the dialog the keyboard and presses Escape through the server's keyboard: the three steps passed in 3 of 3 full
runs since. `location-allowed` failed in 1 of those runs and every run after WSL restarted: the page's answer comes
from GeoClue, which WebKit starts on the system bus and which gives up (error 2) only after about 27 s, so the step
now waits up to 40 s for it (2 of 2). Seen twice, under load: `dialog-answered` (the Return for the prompt reached no
window; the prompt showed with its text selected), then `page-menu` behind it. A loop of the dialog steps under CPU
load with the focus trace failed 4 of 10 rounds: the confirm's pop-up closed and gave the page's window the keyboard
back, the window took that as its page slot focused again and gave the page the keyboard after its next frame, and
under load that frame came after the page's prompt had opened and taken the keyboard (32 ms later). The page's slot
no longer takes the keyboard while one of the shell's dialogs shows (1 of 20 rounds still failed, 12 ms after the
prompt): the WebKitGTK layer's request for the keyboard also waited in Xlib's buffer until GTK's loop next flushed
it, and so reached the X server after the prompt's own; the layer sends it at once now. 0 of 10 rounds failed under
load with both. The Chrome engine, whose answer reaches the page later, failed 0 of 30 rounds before and after.
Windows'
`certificates` failed in 2 of 2 full runs: the certificate step navigates the tab a page opened (`opener-child`), and
that page's receiver for the security domain's events was added before `SetNewWindow` gave the request its web view,
after which it heard nothing (one event at creation, none for any later navigation). The receiver is added after it
now: the steps up to the opened page and its navigation to example.com failed 2 of 2 before, passed 5 of 5 after (4
certificates). The full Windows run, repeated once the laptop was unlocked (2026-12-11, midday): 50 of 50 steps,
`certificates` and `shortcut-from-page` included.

Checked live on Linux (WSL, Xvfb, 2026-12-10, launched on CEF): 21 of 21 steps. It found what kept WebKitGTK's
pages from loading in that process: Chromium's fork handler gives every child of the browser process a new stack
canary, also the ones GLib forks to start WebKit's processes, which aborted ("stack smashing detected") before
running them; the layer restores the canary in such a child. Also that `MessagePumpGlib` runs GLib's context
there, and the layer's own pump beside it held loads for a minute.

Checked live on Windows 11 (the laptop, 2026-12-10, launched on CEF): 21 of 21 steps. Earlier runs found: the
built-in blocker's lists were only in `chrome-engine`, beside the program a Chrome launch loads, and a launch on CEF
found none (`windows-build` and `linux-build` now copy them beside `openarc` too); WebView2 made a document before
it had the scripts added as its navigation started, so the hiding style missed it (they also run as the content
starts loading now); and a navigation or focus started inside GPUI's update sent the window messages at once,
which GPUI dispatched while it was borrowed and then closed the window (WebView2's calls for them now run from the
message loop right after). WebView2 answered every step: InPrivate pages, live switches both ways, the location
prompt through the shell's prompt (the answer reaches the page, "Location granted"), the download in the run's
folder, the dialogs and the context menu. A download once went to the Downloads folder in the home folder when the
run's folder in the preferences had lost its backslashes (a run's own mistake, not the shell's: Settings fall back
there for a folder that does not exist).

## Ladybird on Windows and Linux

Linux runs Ladybird beside the Chrome engine as the Mac does, in a process of its own (`openarc-ladybird`, built by
`script/ladybird_linux.sh`; [ladybird-engine.md](ladybird-engine.md#linux)). `linux_check.py` plays its steps after
the Chrome engine's (`checks.ladybird_steps`): `ladybird-switch` (Settings' engine to Ladybird, every tab moves live),
`ladybird-page`, `ladybird-internal-page` (`openarc://extensions` shows the app's page for it), `ladybird-find`
(Ladybird's matches counted in the find bar), `ladybird-password-fill-asked` and `-filled` (the sign-in the Chrome
steps kept is offered on Ladybird's form and fills it), `ladybird-dialog-*` (confirm and prompt in the shell's
dialogs, answered with Return), `ladybird-permission-*` (the shell's prompt for notifications; Block cancels the
request, as in the Mac app), `ladybird-download` (into the run's folder), `ladybird-blocker` (the ad picture and the
tracker blocked by Ladybird's own blocker with OpenArc's lists), `ladybird-handover-sign-in` (a web sign-in's
callback reaches the shell), `ladybird-fullscreen-*` (the page takes the window; Escape in the page gives it back) and
`ladybird-back` (Chrome again, every tab moves back).

Checked live on Linux (WSL, Xvfb, 2026-12-10): all 27 steps pass, after the Chrome engine's sign-in steps (the last
fullscreen step in a run of its own after its fix). What it found and fixed: Ladybird opens its own FFmpeg by name at
run time, so the package missed it and WebContent crashed at every page; Escape in a fullscreen page went to the
shell's kept shortcuts first, and the page lost the keyboard when the shell laid its holder out for fullscreen.

The steps after those check what the shell shows for a Ladybird page (`engine-controls.html`): `ladybird-select`
(the select list in the shell's menu, an option chosen with the keyboard), `ladybird-colour` and `ladybird-file` (the
shell's prompt for a colour and, with no desktop session on Xvfb, a file's path), `ladybird-context-menu`, `ladybird-print` (a
PDF of the page in the run's download folder) and `ladybird-devtools` (where to connect Firefox). Input methods and
drops were checked with `openarc-ladybird` alone on Xvfb: ibus's pinyin typed 你好 into a field through XIM, and a
file dropped through XDND reached the page's `drop` handler.

Left: frames come from memory (`--force-cpu-painting`), not the GPU.
Windows runs the same process, built natively on the laptop (`script/ladybird_windows.sh`;
[ladybird-engine.md](ladybird-engine.md#windows)), and `windows_check.py` plays the same steps where `windows-build`
laid it out (`ladybird\` beside the shell). Checked live on Windows (the laptop, 2026-12-11), the `ladybird-*` steps
alone: 30 of 35 pass. `ladybird-password-fill-asked` and `-filled` need the sign-in the Chrome steps keep first, which
a run of the Ladybird steps alone does not have. What it found and fixed: the pages showed nothing, as the shell's window
draws with DirectComposition and has no redirection surface for a child window's GDI drawing (the page windows are
layered now, with a manifest declaring Windows 10), and a page window made after its holder was laid out kept the size it
was made with; on a fresh Windows, sites whose root the system's store had not fetched yet failed TLS
(a patch of OpenArc's, out since Ladybird 2026.53.1 brings Mozilla's roots on Windows).

Played again on the laptop (2026-12-11, morning): `ladybird-file` finds the system's file dialog from the desktop
session and `ladybird-file-chosen` names the chosen file; `ladybird-password-fill-asked` and `-filled` pass after the
Chrome engine's sign-in steps; `ladybird-handover-sign-in` passes, run alone and in the whole scenario (the earlier
failure did not come back). Windows' pages now take an input method's composition as marked text, text and links
dragged from other apps (OLE) and a touchpad's fractions of a notch as pixels; `windows_check.py` has their steps
(`checks.ladybird_steps`' `input_steps`, `engine-input.html`). `ladybird-wheel-fraction` and `-sideways` pass (a
third of a notch scrolls 40 pixels down, and sideways). Played on the unlocked laptop (2026-12-11, midday):
`ladybird-drop-text` and `-drop-link` pass. Neither had ever worked: Ladybird keeps only files of a drag from
another app in its drag data store, so it ended the drop of text or a link canceled and the view never heard of it
(`drop-from-other-apps.patch` hands the view such a drop, [ladybird-engine.md](ladybird-engine.md)); and the check's
action that runs in the desktop session dropped the link's drag, its command past the 261 characters a scheduled
task holds (a batch file runs a longer one now). `ladybird-ime-*` stay unplayed: the laptop has only the Russian and
English keyboards, and the Korean keyboard alone types plain letters (the input method comes with Korean added in
Settings); the step says so now instead of typing "gks". The check's actions that need the front window press Alt
first when Windows refuses it (an app of the person's came forward since). Left on Windows: the input method steps,
the renderer sandbox, the camera and the audio device list (Ladybird has none on Windows yet), and GPU presentation,
as on Linux.

The whole Windows scenario on the Chrome engine with Ladybird, on the unlocked laptop (2026-12-11, midday): 158 of
162 steps (141 of 155 on the locked desktop before). A page's beforeunload question that a reload asked took no
Escape or Return: Windows shows a dialog without the keyboard while another app is in front, so the page kept it;
the shell's dialogs take the keyboard of their thread as they open, and `beforeunload-*`, the HTTP sign-in, print
and Developer Tools steps after them pass. `link-status` passes with the real pointer. Restart and Update on the
update toast, clicked with the real pointer over the opened toast (it opens only while the window is active), quits
the app and starts the installer (a dev build has no release key, so the installer's check stops it there).
Checkboxes off the Mac showed a dot for the checkmark symbol; the shell draws its own now. Still failing:
`ladybird-handover-sign-in` in the whole scenario (it hands over the previous step's app link; it passed alone
earlier), `chat-show` in the whole scenario (the chat opens with the next steps, which pass), and the input method
steps above.
