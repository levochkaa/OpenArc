# Picture in Picture

A video moved to Picture in Picture plays in Chromium's own window, which draws the video, and OpenArc draws the
controls over it in a clear panel of its own, through an override of Chromium's window
(`Chromium/chromium_src/chrome/browser/ui/views/overlay`). WebKit pages use the system's Picture in Picture and keep its controls.

The manual Picture in Picture command can open a paused video. Automatic Picture in Picture on a tab switch still
requires a playing video. GPUI releases the controls when Chromium hides its video window. Chromium can reuse that
window. Closing the last window also quits the shell when only the floating video controls remain.

Leaving the window does the same for the video on screen, and coming back ends it (`ui/window/out_of_sight.rs`): on the
Mac when other windows hide the window, the front app's windows cover half of the page or more, or the window goes to
the Dock or stays on another Space; on Windows, X11 and Wayland when the window is minimized or the system reports it
hidden. A video that has had no sound, one in fullscreen and a locked or sleeping screen are left alone. The same
setting (Settings ▸ Advanced) turns both off.

## The window

- **Top bar.** Back to Tab (the arrow at the left), the site's icon and host without `www.` in the middle, which also
  go back to the tab, and Minimize and Close at the right. Minimize and Close spell out their titles from a window
  280 pt wide, Back to Tab from 400 pt. Keys are 28 pt high with 10 pt sides (8 under 280 pt), corner radius 6,
  white at 10 % (15 % on hover and press), 12 pt medium titles; a press shrinks a key to 0.95.
- **Middle.** Play and pause, with 10 seconds back and forward beside them, previous and next track when the page's
  Media Session has them, and a call's microphone, hang-up and camera in their place. Play is 48 pt, 50 pt from
  400 pt and 75 pt from 600 pt.
- **Bottom.** The seek bar, the time (`1:30:46 / 3:59:59`, or LIVE), mute and the level. Skip Ad sits above them when
  the page offers it.
- Controls show while the pointer moves over the window and fade (0.2 s) 3 s after it stops while the video plays,
  hiding the pointer too. The video dims to black at 33 % under them. Until the window has been used, the top bar
  stays, so the site's name is always there for a page Chromium does not trust for media yet.
- The window has 6 pt corners and a 1 pt white border at 12 %. A double click on the video goes back to the tab.

## Moving and resizing

- A drag moves the window inside the screen's visible frame, 10 pt from its edges; past an edge the window follows
  35 % of the pointer.
- A release faster than 350 pt/s throws the window into the corner within 45° of its direction, on a spring of
  response 0.9 and damping 0.9 that starts at the release speed. A slower release, or one aimed at no corner, leaves
  the window where it is, back inside the screen. Reduce Motion turns throws off.
- The outer 6 pt resize the window from that edge or corner, keeping the video's shape and the opposite edges,
  between 224 × 126 pt and 0.617 of the screen's width.

## Leaving

| Button | Window | Video | Tab |
| --- | --- | --- | --- |
| Back to Tab, the site, a double click | closes | keeps playing | shown, its window in front of every app |
| Minimize | closes | keeps playing behind the tab's mini player | stays where the user is |
| Close | closes | pauses; the mini player stays | stays where the user is |

The panel records the button (`BrowserPictureInPictureExit`) and `BrowserChromeModel` reads it when the page reports
its video out of Picture in Picture. A window without OpenArc's controls (WebKit's) says nothing, and a video that
keeps playing after it closed came back through its own "back to tab": its tab shows and its window comes forward,
unless the tab was already the shown one.

## The bridge

`Chromium/chromium_src/chrome/browser/ui/views/overlay/video_overlay_window_native_widget_mac.mm` and
`video_overlay_window_views.cc` talk to the app with two notifications on the window's `NSWindow`, in process:

- `OpenArcPictureInPictureStateDidChange` (Chromium to the app): visibility, playback, position, duration and rate,
  mute and level, the buttons the page offers, the source title, the favicon, the video's natural size, whether the
  title must stay and whether Chromium's own prompt (automatic Picture in Picture) is up. Changes in one task post
  once. `closed` ends the window.
- `OpenArcPictureInPictureCommand` (the app to Chromium): `attach` hides Chromium's controls for good; then
  `playPause`, `seekBy`, `seekTo`, `previousTrack`, `nextTrack`, `skipAd`, `toggleMicrophone`, `toggleCamera`,
  `hangUp`, `toggleMute`, `setVolume`, `backToTab`, `minimize`, `close` and `refresh`.

Without the app's `attach` (an app built before this), Chromium's own controls stay. While Chromium's prompt is up,
the panel steps aside so the prompt takes the clicks. The app's side is
`Desktop/openarc-shell/src/ui/pip.rs`; the panel is a child window of Chromium's, so it moves
with it, never takes the keyboard and does not activate the app. Keyboard control stays with Chromium's window when
it is key (Space, the arrows).

## Windows and Linux

The GPUI shell does the same over the Chrome engine's video window there. The override's non-Mac branch reports the
window to OpenArc's embedding layer (`openarc_engine_hooks.h`'s `g_picture_in_picture_opened` and
`g_picture_in_picture_state`, `Chromium/engine/openarc/embed_picture_in_picture.cc`), which numbers the window and
hands its state to the shell (embedding table version 12: `oa_chrome_more_events`' `picture_in_picture_state`, with
the window's HWND or X11 window) and takes the same commands (`pip_command`), the window's frame and its screen's work
area in DIPs (`pip_frames`) and its moves (`pip_set_frame`). The shell's controls are `Desktop/openarc-shell/src/ui/pip.rs`,
the Mac's, over `ui/pip_native.rs` in place of `openarc_native::pip`: no child windows move with another there, so
the controls' pop-up follows the video window each frame (`openarc_native::overlay::follow`), owned by it on Windows
so it stays over it without taking the activation. An engine before version 12, or a shell that takes no state,
keeps Chrome's own controls.

On X11 without a compositing manager, GPUI uses XShape to keep the video visible between controls. Each button and
the playback time have an opaque background. Reopen Picture in Picture after switching compositors.
