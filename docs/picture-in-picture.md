# Picture in Picture

A video moved to Picture in Picture plays in Chromium's own window, which draws the video, and OpenArc draws the
controls over it in a clear panel of its own, through an override of Chromium's window
(`Chromium/chromium_src/chrome/browser/ui/views/overlay`). WebKit pages use the system's Picture in Picture and keep its controls.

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
| Back to Tab, the site, a double click | closes | keeps playing | shown |
| Minimize | closes | keeps playing behind the tab's mini player | stays where the user is |
| Close | closes | pauses; the mini player stays | stays where the user is |

The panel records the button (`BrowserPictureInPictureExit`) and `BrowserChromeModel` reads it when the page reports
its video out of Picture in Picture. A window without OpenArc's controls (WebKit's) says nothing, and a video that
keeps playing after it closed came back through its own "back to tab".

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
`Sources/Browser/NativeUI/BrowserPictureInPictureWindow.swift`; the panel is a child window of Chromium's, so it moves
with it, never takes the keyboard and does not activate the app. Keyboard control stays with Chromium's window when
it is key (Space, the arrows).
