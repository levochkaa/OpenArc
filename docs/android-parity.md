# Android feature list

Every feature of the iOS app, taken from its code, with the state of each on Android. [android-app.md](android-app.md)
describes how the Android app is built.

- **ID** is stable. Do not reuse or renumber one; add new rows at the end of a section.
- **Feature** is what the iOS app does. Sizes are in points, equal to dp on Android; pt/s is dp/s. Texts in quotes are the
  English strings. A sentence about Android names what replaces an iOS part. Rows without one work the same.
- **iOS source** is the Swift file and its lines when the row was written.
- **Android source** is the Kotlin or C++ file that does it.
- **Checked** says where it was seen working: `apksim`, `emulator API n`, `device` or `unit test`.
- **Status** is `todo`, `partial`, `done` or `n/a` with the reason.

A spring is given by its length and bounce. "Critically damped" means no bounce.

## Browsing

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| BR-01 | The page fills the whole window, behind the status bar and the bottom bar. The engine gets the covered edges as insets (top and side safe area, bar height at the bottom), and small and large viewport units match the expanded and the collapsed bar, so fixed footers ride the bar. | `BrowserMobilePhoneViewController.swift` 735-756 | `ui/shell/BrowserWindow.kt`, `ui/shell/PageStage.kt` | apksim; viewport units need the Chromium engine | partial |
| BR-02 | Status band: an opaque strip under the status bar takes the color of a header pinned to the page's top, else `theme-color`, else the page background. Status text is light over a dark band. | `BrowserMobilePhoneViewController.swift` 887-912 | `ui/shell/PageStage.kt`, `ui/shell/PageLook.kt` | apksim: `theme-color`; a pinned header not seen | partial |
| BR-03 | Status text color while page content scrolls under the clock comes from a 32 px wide snapshot of the band area, taken at most every 0.12 s. | `BrowserMobilePhoneViewController.swift` 1144-1166 | `ui/shell/PageLook.kt` | —; the last picture decides instead of a live snapshot | partial |
| BR-04 | The bar turns dark or light by the page background's luminance (dark under 0.179) with a 0.25 s cross dissolve. Before the page reports a background, a 32 px snapshot of the page under the bar decides 0.15 s later. | `BrowserMobilePhoneViewController.swift` 839-885, 979-998 | `ui/shell/PageLook.kt`, `ui/shell/BarView.kt` | apksim: by background; the snapshot not seen | partial |
| BR-05 | For 0.6 s after a tab switch or after loading ends, the tab's last picture decides the bar and status colors instead of the engine's empty background. | `BrowserMobilePhoneViewController.swift` 29-32, 851-865 | `ui/shell/PageLook.kt`, `ui/shell/PageStage.kt`, `ui/shell/Swipes.kt` | — | partial |
| BR-06 | Side insets (camera column on a foldable) are painted with the page's background or theme color. | `BrowserMobilePhoneViewController.swift` 140-143, 790-792, 891-895 | `ui/shell/PageLook.kt`, `ui/shell/PageStage.kt`, `ui/shell/Swipes.kt` | gallery: a camera at the side | done |
| BR-07 | The bar slides down with page scrolling point for point until only the navigation inset strip is left; its controls fade by the same share. Scrolling moves it only while a finger tracks or a fling runs. | `BrowserMobilePhoneViewController.swift` 1192-1226 | `ui/shell/BarMotion.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-08 | Reaching the top of the page expands the bar (0.09 s, controls 0.12 s). | `BrowserMobilePhoneViewController.swift` 1204-1207, 1267-1290 | `ui/shell/BarMotion.kt`, `ui/shell/BarView.kt` | apksim: by scrolling and by a pull at the top | done |
| BR-09 | Let go with the bar part way down, it springs back up: critically damped, 0.18 s. After a fling it waits until the page stops plus 0.1 s. | `BrowserMobilePhoneViewController.swift` 1228-1265 | `ui/shell/BarMotion.kt` | — | partial |
| BR-10 | A tap on the collapsed strip expands the bar. The recognizer works only while the bar is collapsed. | `BrowserMobilePhoneViewController.swift` 1292-1295 | `ui/shell/BarView.kt` | — | partial |
| BR-11 | A site with Collapse Bottom Bar off keeps the bar expanded while scrolling. | `BrowserMobilePhoneViewController.swift` 1200-1203 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarMotion.kt` | — | partial |
| BR-12 | Tap the tab stack: opens the tab switcher. With no open tabs it opens search instead. | `BrowserMobilePhoneViewController.swift` 469, 2569-2577 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-13 | Hold the tab stack 0.5 s: medium haptic, opens the Spaces sheet. | `BrowserMobilePhoneViewController.swift` 470-473, 3318-3323 | `ui/shell/BrowserWindow.kt` | apksim: the hold; the haptic not felt | partial |
| BR-14 | Tap New Tab: opens search for a new tab. | `BrowserMobilePhoneViewController.swift` 474-477 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-15 | Hold New Tab 0.5 s: medium haptic, starts the voice assistant. | `BrowserMobilePhoneViewController.swift` 478-481, 3189-3194 | `ui/ai/VoiceAssistantView.kt`, `ui/shell/BrowserWindow.kt` | apksim: the hold; the haptic not felt | partial |
| BR-16 | Tap the page menu chevron: opens the page menu (only when tabs are restored and nothing else is open). It closes Find in Page first. | `BrowserMobilePhoneViewController.swift` 482, 1572-1575 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-17 | Hold the page menu chevron 0.5 s: medium haptic, opens the share sheet for the page. | `BrowserMobilePhoneViewController.swift` 483-486, 3182-3187 | `ui/shell/BrowserWindow.kt`, `ui/shell/PageMenus.kt` | apksim: the share intent goes out; it has no share sheet | partial |
| BR-18 | The tab stack shows pictures of the last two tabs other than the current one; its accessibility value is the number of open tabs. | `BrowserMobilePhoneViewController.swift` 1000-1013 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-19 | On an `http` page the bar shows an insecure badge. | `BrowserMobilePhoneViewController.swift` 667 | `ui/shell/BarView.kt` | apksim | done |
| BR-20 | The bar hides while Find in Page is up. | `BrowserMobilePhoneViewController.swift` 672, 1991 | `ui/shell/BrowserWindow.kt` | apksim | done |
| BR-21 | Loading line on the bar's top edge follows page progress. The switcher, search and the page menu hide it. | `BrowserMobilePhoneViewController.swift` 107-109, 658-660 | `ui/shell/LoadingLine.kt` | apksim | done |
| BR-22 | Home: with no page open (no tab or `about:blank`) the app backdrop and the logo fill the screen, and the bar shows Spaces, New Tab and Settings. | `BrowserMobilePhoneViewController.swift` 1126-1140 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-23 | The home logo fades out in 0.15 s when search or a panel opens and returns in 0.25 s. A drag anywhere on the backdrop turns it. | `BrowserMobilePhoneViewController.swift` 100-106, 445-450 | `ui/shell/BrowserWindow.kt`, `ui/shell/HomeLogo.kt` | apksim | done |
| BR-24 | Closing the last tab returns to the home; search opens over it. | `BrowserMobilePhoneViewController.swift` 2812-2823 | `ui/shell/BrowserWindow.kt` | — | partial |
| BR-25 | A page that opens a tab of its own flies into the tab stack: critically damped 0.25 s (vertical 0.18 s), over a card growing from 0.78 of the screen to full (0.42 s), the new page clearing out of black in 0.375 s. | `BrowserMobilePhoneViewController.swift` 2202-2264 | `ui/shell/Flights.kt` | apksim | done |
| BR-26 | A tab opened in the background fans the stack's back card out from under the front one; the page stays. | `BrowserMobilePhoneViewController.swift` 396 | `ui/shell/TabStackView.kt` | — | partial |
| BR-27 | Share: the sheet carries the page URL only, for `http` and `https` pages. On a compact window it morphs from the control that opened it, on a wide one it is a popover at that control. | `BrowserMobilePhoneViewController.swift` 329-333, 3581-3598 | `ui/shell/PageMenus.kt` | apksim: the intent; the share sheet is the system's | partial |
| BR-28 | Copy Link puts the URL on the clipboard, gives a success haptic, closes the menu and shows the toast "Copied URL" above the bar. | `BrowserMobilePhoneViewController.swift` 1750-1758 | `ui/shell/PageMenus.kt`, `ui/shell/Toasts.kt`, `PageCommands.kt` | apksim | done |
| BR-29 | Find in Page works only in browsing mode on an eligible page and closes when the window goes inactive or any panel, search or the switcher opens. | `BrowserMobilePhoneViewController.swift` 3325-3328, 3456-3459 | `ui/shell/BrowserWindow.kt`, `ui/search/FindBar.kt` | apksim, gallery | done |
| BR-30 | Shortcut Ctrl+F (Cmd+F): Find in Page, taking priority over the system's own handling. | `BrowserMobilePhoneViewController.swift` 46-53 | `ui/shell/BrowserWindow.kt` | apksim, gallery | done |
| BR-31 | Shortcut Ctrl+L (Cmd+L): opens search with the current address, replacing the page. | `BrowserMobilePhoneViewController.swift` 54-57, 3393-3397 | `ui/shell/BrowserWindow.kt` | apksim, gallery | done |
| BR-32 | Shortcut Ctrl+T (Cmd+T): opens search for a new tab; closes the page menu first. | `BrowserMobilePhoneViewController.swift` 58-61, 3418-3421 | `ui/shell/BrowserWindow.kt` | apksim, gallery | done |
| BR-33 | Shortcut Ctrl+W (Cmd+W): closes the current tab, in browsing mode only. | `BrowserMobilePhoneViewController.swift` 62-65, 3423-3427 | `ui/shell/BrowserWindow.kt` | apksim, gallery | done |
| BR-34 | Shortcut Ctrl+R (Cmd+R): always reloads, never stops. | `BrowserMobilePhoneViewController.swift` 66-69, 3429 | `ui/shell/BrowserWindow.kt` | — | partial |
| BR-35 | Escape: closes the page menu or search, leaves the switcher for the current tab, or closes Find in Page. | `BrowserMobilePhoneViewController.swift` 70, 3431-3439 | `ui/shell/BrowserWindow.kt`, `ui/kit/Window.kt` | apksim | done |
| BR-36 | A tab's picture is taken 0.6 s after loading ends, on leaving the tab, and when the window goes inactive. Width is 0.66 of the window. It is skipped while the page is shrunk into a card. | `BrowserMobilePhoneViewController.swift` 295, 649-656, 3456-3463, 4235-4251 | `ui/shell/BrowserWindow.kt` | apksim | done |
| BR-37 | A tab switched to before its page loaded keeps its last picture over the page until loading ends, at most 3 s, then fades it in 0.15 s. | `BrowserMobilePhoneViewController.swift` 4200-4233 | `ui/shell/PageLook.kt`, `ui/shell/PageStage.kt`, `ui/shell/Swipes.kt` | — | partial |
| BR-38 | The status bar is light over the switcher, search, home, a chat and the row of cards of a swipe. | `BrowserMobilePhoneViewController.swift` 80-91 | `ui/shell/PageLook.kt` | apksim | partial |
| BR-39 | Bar geometry: New Tab 76 by 40 pt, round buttons 34, controls 12 pt from the bar's top. Height is 12 + 40 + the larger of 12 and the bottom inset minus 10; the collapsed strip is the larger of 12 and the bottom inset. | `BrowserMobilePhoneBarView.swift` 14-17, 204-209 | `ui/shell/BarView.kt`, `ui/shell/TabStackView.kt` | apksim | done |
| BR-40 | Tab stack: two cards 25.8 by 29.3 pt with 3.35 corners, turned 8.7 and -19.4 degrees, in a 76 by 64 pt touch area. | `BrowserMobilePhoneBarView.swift` 179, 282-289 | `ui/shell/BarView.kt`, `ui/shell/TabStackView.kt` | apksim | done |
| BR-41 | A stack card without a picture is blank and translucent, and the front one cuts the back one out. | `BrowserMobilePhoneBarView.swift` 291-299, 418-442 | `ui/shell/TabStackView.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-42 | A background tab fans out of the stack in 0.285 s. | `BrowserMobilePhoneBarView.swift` 356-376 | `ui/shell/TabStackView.kt` | — | partial |
| BR-43 | In landscape the bar's side controls move in by the side insets (left minus 24, right minus 8 pt). | `BrowserMobilePhoneBarView.swift` 168-180 | `ui/shell/TabStackView.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-44 | Bar controls stop taking taps once the bar is more than half collapsed. | `BrowserMobilePhoneBarView.swift` 240-248 | `ui/shell/BarView.kt` | — | partial |
| BR-45 | Press feedback on the bar: New Tab scales to 0.95 in 0.1 s, round buttons to 0.92 in 0.1 s, the tab stack to 0.85 in 0.3 s. | `BrowserMobilePhoneBarView.swift` 129-135 | `ui/shell/BarView.kt` | —; the feel needs a device | partial |
| BR-46 | The insecure badge is an 18.7 pt slashed lock on the page menu chevron. | `BrowserMobilePhoneBarView.swift` 93-109, 267-269 | `ui/shell/BarView.kt` | apksim | done |
| BR-47 | On the home and in the switcher the left button is Spaces and the right one Settings (gear). | `BrowserMobilePhoneBarView.swift` 111-125 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim | done |
| BR-48 | The bar keeps its material over the grid switcher and drops it over the cards. | `BrowserMobilePhoneBarView.swift` 219-231 | `ui/shell/BarView.kt`, `ui/shell/Switching.kt` | apksim | done |
| BR-49 | A collapsing bar comes back only after 7 pt of scrolling the other way; repeated reports of the same offset move nothing. | `BrowserMobileBarScrolling.swift` 10, 23-40 | `ui/shell/BarScrolling.kt` | unit test, apksim | done |
| BR-50 | Holding a control gives a light haptic after 0.12 s; a quick tap gives none. Release returns it in 0.1 s. | `BrowserMobilePressFeedback.swift` 12-14, 57-87 | `ui/shell/BarView.kt` | —; the feel needs a device | partial |
| BR-51 | A toast is a blue tile 49 pt high with 14 pt corners, its center 49 pt above the bar. It pops in on a 0.3 s spring (bounce 0.25), stays 2.8 s and leaves in 0.12 s; a newer one replaces it. | `BrowserMobileToast.swift` 7-11, 53-81 | `ui/shell/Toasts.kt` | apksim, gallery | done |
| BR-52 | App backdrop behind the home and the switcher: a dark blue gradient of six stops with a warm glow from the right edge at 0.54 of the height. | `BrowserMobileAppBackdrop.swift` 13-25, 40-66 | `ui/switcher/AppBackdrop.kt` | apksim | done |
| BR-53 | Site icons: the loaded page's declared icons, square ones near 64 px first, SVG last, tried in order until one decodes; other tabs get the site's `/favicon.ico`. Kept at 96 px per host, `www.` ignored. | `BrowserMobileFavicons.swift` 12, 42-59, 141-187 | `ui/switcher/Favicons.kt` | apksim | done |
| BR-54 | An icon too dark for the dark interface sits on a light rounded plate; a blank icon is refused. | `BrowserMobileFavicons.swift` 61-70, 104-131 | `ui/switcher/Favicons.kt` | apksim: icons; the plate not seen | partial |
| BR-55 | Home logo: a touch lifts it to 1.2 of its size with a shadow and a medium haptic; one finger drags it. | `BrowserMobileHomeLogo.swift` 21, 55-74, 115-129, 159-174 | `ui/shell/HomeLogo.kt` | unit test, apksim; haptics not felt | done |
| BR-56 | Home logo: two fingers scale it from 0.5 to 2.5 and turn it. | `BrowserMobileHomeLogo.swift` 131-157 | `ui/shell/HomeLogo.kt` | — | partial |
| BR-57 | Home logo: let go, it springs back in 0.55 s with 0.3 bounce and a light haptic. | `BrowserMobileHomeLogo.swift` 176-193 | `ui/shell/HomeLogo.kt` | unit test, apksim; haptics not felt | done |
| BR-58 | Home logo: a finger moving across the backdrop turns it like a wheel of 50 pt radius. Let go faster than 0.3 rad/s it coasts and slows to the next upright turn, otherwise it rolls back. Its light stays put on the screen. | `BrowserMobileHomeLogo.swift` 14-29, 90-109, 204-260 | `ui/shell/HomeLogo.kt` | unit test, apksim; haptics not felt | done |
| BR-59 | Loading line: 2 pt high, blue head trailing through violet to lilac over 400 pt, a haze 14 pt above and 6 below and a bloom at the head. It starts at 5 percent and its head follows progress critically damped (13 per second). | `BrowserMobileLoadingLine.swift` 5-41, 94-120 | `ui/shell/LoadingLine.kt` | apksim | done |
| BR-60 | Loading line end: once the page is loaded and the head passes 0.93 of the width it melts away from the left in 0.72 s and fades in the last 0.25 s. | `BrowserMobileLoadingLine.swift` 22-27, 80-88 | `ui/shell/LoadingLine.kt` | — | partial |
| BR-61 | Adaptive Dark Mode: with it on and the system dark, sites without a dark theme are recolored before they draw, except excluded hosts. Open pages follow the switch and the system's appearance at once. | `BrowserSiteDarkMode.swift` 12-118 | — | — | todo |
| BR-62 | Status band: while the page is scrolled, a light blur under the clock replaces the solid band as it slides off. | `BrowserMobileBackdrop.swift` 94-158 | `ui/shell/PageStage.kt` | —; the band stays solid | todo |
| BR-63 | Bar material: a thin blur with a white wash in light mode (0.38 at the top to 0.2 at the bottom) and a hairline of 0.1 opacity. It turns into dark glass as a panel opens. | `BrowserMobileBackdrop.swift` 167-230, 322-363 | `ui/shell/BarView.kt`, `ui/shell/PanelSurface.kt` | apksim | done |
| BR-64 | Pull to refresh: a 26 pt ring appears after 90 pt of stretch and the page reloads when released past 150 pt. It reloads after the page springs back (0.5 s, no bounce). | `BrowserPullToRefresh.swift` 19-21, 69-72, 93-140 | `ui/shell/PullToRefresh.kt` | apksim | done |
| BR-65 | The refresh ring fills to 85 percent, spins once per 0.9 s, sits 21 pt under the safe area and is gray on light pages, white on dark ones. | `BrowserPullToRefresh.swift` 74-91, 143-181 | `ui/shell/PullToRefresh.kt` | apksim | done |
| BR-66 | Pulling past the top follows a softer rubber band than the system's (dimension 850). It can be caught mid-return. | `BrowserPullToRefresh.swift` 57-67, 95-108 | `ui/shell/PullToRefresh.kt` | — | partial |
| BR-67 | Long press on a link shows a live preview of its page and a menu titled with the address without http, https and www. | `BrowserWebKitEngine.swift` 60-93, 2067-2143 | `ui/shell/PageMenus.kt` | apksim: the menu; no live preview of the page | partial |
| BR-68 | Tapping the link preview opens the link in the same tab. | `BrowserWebKitEngine.swift` 2124-2131 | — | no live preview | todo |
| BR-69 | Link menu: Open Link, in the same tab. | `BrowserWebKitEngine.swift` 2091-2093 | `ui/shell/PageMenus.kt` | apksim | done |
| BR-70 | Link menu: Open in New Tab. The preview's page becomes the tab, so it does not load twice. | `BrowserWebKitEngine.swift` 2094-2097, 961-974, 1392-1403 | `ui/shell/PageMenus.kt` | —; loads anew without a preview | partial |
| BR-71 | Link menu: Open in Background Tab. The page loads when the tab is first shown. | `BrowserWebKitEngine.swift` 2098-2101, 476-504; `BrowserMobileWorkspace.swift` 312-341 | `ui/shell/PageMenus.kt`, `BrowserWorkspace.kt` | unit test | partial |
| BR-72 | Link menu: Copy Link. | `BrowserWebKitEngine.swift` 2102-2104 | `ui/shell/PageMenus.kt`, `ui/shell/Toasts.kt` | — | partial |
| BR-73 | Link menu: Share Link opens the share sheet. | `BrowserWebKitEngine.swift` 2105-2118 | `ui/shell/PageMenus.kt` | apksim: the intent; the share sheet is the system's | partial |
| BR-74 | Long press on anything else shows the engine's own menu: image save and copy, text selection actions. Android needs its own for images. | `BrowserWebKitEngine.swift` 2072-2077 | `ui/shell/PageMenus.kt` | — | partial |
| BR-75 | The engine's edge swipes go back and forward in history with the page's picture. Android gives back to system Back; forward stays in the page menu. | `BrowserWebKitEngine.swift` 1362 | `ui/shell/WindowBack.kt` | apksim: Back; the progress of the gesture not seen | partial |
| BR-76 | The browser opens http and https addresses and `about:blank`. Any other address shows "This address is not supported. Enter an http or https address." | `BrowserWebKitEngine.swift` 417-435, 1417-1424 | — | — | todo |
| BR-77 | A page that opens a window (`window.open`, `target=_blank`) gets a tab with the opener kept. Closing itself closes the tab without archiving. | `BrowserWebKitEngine.swift` 925-939, 2042-2063; `BrowserMobileWorkspace.swift` 1187-1229, 1268-1278 | `ui/shell/BrowserWindow.kt`, `BrowserWorkspace.kt` | unit test, apksim | done |
| BR-78 | With Pop-ups blocking on, pages may open windows only from a tap. | `BrowserWebKitEngine.swift` 331-341, 1340-1341 | — | — | todo |
| BR-79 | Find on Page opens with the last searched text, shared by regular tabs. Text searched in a private tab is not kept. | `BrowserWebKitEngine.swift` 797-834, 1156-1160 | `FindBar.kt` | apksim | partial |
| BR-80 | Find on Page is off while the page loads, on an error, or under a page dialog. It closes on a tab change and on navigation, but not on a jump within the page. | `BrowserWebKitEngine.swift` 784-793, 1430-1436 | `FindBar.kt` | apksim | partial |
| BR-81 | Page Zoom scales the text, not the layout, and lasts while the tab stays loaded, across its navigations. | `BrowserWebKitEngine.swift` 641-651, 1187-1196 | — | — | todo |
| BR-82 | Desktop sites send a macOS Safari user agent, mobile ones an iPhone Safari one with the system's version. Android sends Chrome's. | `BrowserWebKitEngine.swift` 1639-1655, 1705-1723 | — | — | todo |
| BR-83 | The tab remembers its desktop or mobile choice while open. Switching reloads from the network. | `BrowserWebKitEngine.swift` 653-661, 1667-1685 | `WebPage.kt`, `ui/search/PageCommands.kt` | — | partial |
| BR-84 | The Chrome Web Store always loads as a desktop site. | `BrowserWebKitEngine.swift` 1639-1641 | — | — | todo |
| BR-85 | With HTTPS Only on, a page that does not answer over HTTPS fails instead of falling back to HTTP. localhost, 127.0.0.1 and [::1] are exempt. | `BrowserWebKitEngine.swift` 1710-1717 | — | — | todo |
| BR-86 | The progress never goes back during one load. | `BrowserWebKitEngine.swift` 1486-1488 | — | — | todo |
| BR-87 | A file the engine cannot show, or one sent as an attachment, downloads. The page stays as it was. | `BrowserWebKitEngine.swift` 1821-1852, 1503-1520 | — | — | todo |
| BR-88 | `blob:` and `data:` links marked for download save too, with the page as their source. | `BrowserWebKitEngine.swift` 1737-1753 | — | — | todo |
| BR-89 | Clearing history empties back and forward of every open regular tab; their pages reload. | `BrowserWebKitEngine.swift` 1061-1079 | — | — | todo |
| BR-90 | Reload after a failed load repeats the address that failed. | `BrowserWebKitEngine.swift` 523-535, 1620-1628 | — | — | todo |
| BR-91 | Header color detection: the topmost pinned element 1 px from the top at mid width, opaque and spanning 5 to 95 percent of it. Checked on scroll, resize, transitions and 250 ms later. | `BrowserMobilePageTools.js` 191-280 | — | — | todo |
| BR-92 | In a tab opened on a blank page an entered address replaces it instead of adding a tab. | `BrowserMobileWorkspace.swift` 504-520, 480-494 | `BrowserWorkspace.kt` | unit test | partial |

## Page menu

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| PM-01 | The page menu grows out of the bar to its full height with 36 pt corners: 0.42 s, cubic (0.3, 1, 0.3, 1). | `BrowserMobilePhoneViewController.swift` 34-42, 1299-1314 | `ui/shell/Panels.kt`, `ui/shell/PanelSurface.kt` | apksim | done |
| PM-02 | Tapping outside closes it in 0.5 s, cubic (0.25, 1, 0.2, 1). The page dims by black 0.2 over 0.25 s while it is open. | `BrowserMobilePhoneViewController.swift` 1326-1340, 1484-1490 | `ui/shell/Panels.kt` | apksim: Escape and the dimming; the tap outside not tried | partial |
| PM-03 | Drag the menu down to close: more than 80 pt or faster than 500 pt/s. Dragged up it gives with a rubber band, never past the safe area. Otherwise it springs back in 0.32 s. | `BrowserMobilePhoneViewController.swift` 3937-3998, 4271-4279 | `ui/shell/PanelSurface.kt`, `ui/shell/Panels.kt` | unit test; the drag not tried | partial |
| PM-04 | A menu taller than the screen (landscape) keeps its top at the safe area and lets the last rows go below the edge. | `BrowserMobilePhoneViewController.swift` 346-351 | `ui/shell/Panels.kt` | apksim: on Android the rows scroll | done |
| PM-05 | The tab stack and chevron ride the menu's top edge as copies and fade in 0.12 s. | `BrowserMobilePhoneViewController.swift` 1375-1399 | `ui/shell/PanelSurface.kt`, `ui/shell/BarView.kt` | apksim: at rest | partial |
| PM-06 | Back button in the address row, off when there is no history. The menu stays open. | `BrowserMobilePhoneViewController.swift` 1576, 1667 | `PagePanel.kt` | apksim | partial |
| PM-07 | Forward button in the address row, off when there is nothing ahead. The menu stays open. | `BrowserMobilePhoneViewController.swift` 1577, 1667 | `PagePanel.kt` | apksim | partial |
| PM-08 | Reload button: stops an active load, reloads an idle page. Off for a chat and a blank tab. | `BrowserMobilePhoneViewController.swift` 1578, 1668-1669 | `PagePanel.kt` | apksim | partial |
| PM-09 | Copy Link button, enabled for `http` and `https` pages only. | `BrowserMobilePhoneViewController.swift` 1579, 1668 | `PageCommands.kt` | apksim | done |
| PM-10 | The address capsule shows the host without `www.` plus a non-default port; other schemes show the whole address; a chat shows "OpenArc Chat". | `BrowserMobilePhoneViewController.swift` 600-611, 1662-1665 | `PagePanel.kt` | apksim | partial |
| PM-11 | An `http` page shows "Not Secure" before the host. | `BrowserMobilePhoneViewController.swift` 1666 | `PagePanel.kt` | apksim | done |
| PM-12 | Tapping the address turns the menu into search in place: the menu fades out in 0.15 s, search fades in over 0.1 s with the full address filled in, and the page stays full screen under the menu's dimming. | `BrowserMobilePhoneViewController.swift` 1511-1568 | `PagePanel.kt`, `SearchPanel.kt` | apksim | done |
| PM-13 | Tile Find on Page: closes the menu and opens the find bar with the keyboard. Enabled on web pages. | `BrowserMobilePhoneViewController.swift` 1623-1630 | `PageCommands.kt`, `FindBar.kt` | apksim | done |
| PM-14 | Tile Reader Mode, or Hide Reader Mode while reading: toggles and closes the menu. Enabled on web pages. | `BrowserMobilePhoneViewController.swift` 1632-1643 | `PageCommands.kt` | apksim | done |
| PM-15 | Tile Pin: a tap opens a menu of places to pin the page to. Off for private tabs, non-web pages and when there are no Spaces. The mobile tab stays open. | `BrowserMobilePhoneViewController.swift` 1644-1651, 1804-1814; `BrowserMobilePagePanel.swift` 400-409 | `PageCommands.kt` | apksim | done |
| PM-16 | Tile Unpin replaces Pin when the Space the Spaces sheet shows already has this address pinned. A plain tap removes the pinned copy; there is no menu. | `BrowserMobilePhoneViewController.swift` 1621, 1808-1809 | `PageCommands.kt` | apksim | done |
| PM-17 | Pin menu, first item: Favorite in App. | `BrowserMobilePhoneViewController.swift` 1771-1775 | `PageCommands.kt` | apksim | partial |
| PM-18 | Pin menu, section "Pin to Space:" lists every Space by name and icon. | `BrowserMobilePhoneViewController.swift` 1776-1786 | `PageCommands.kt` | apksim | done |
| PM-19 | Pin menu, submenu "Pin to Folder…" lists the folders of the Space the Spaces sheet shows; it is absent when there are none. | `BrowserMobilePhoneViewController.swift` 1787-1800 | `PageCommands.kt` | apksim | partial |
| PM-20 | Tile Share: the share sheet rises over the menu; the menu closes when the sheet is done. | `BrowserMobilePhoneViewController.swift` 1652-1660 | `PageCommands.kt` | apksim | partial |
| PM-21 | Display Options opens and closes in place on a critically damped 0.25 s spring, the panel growing upward. Shown for web pages only. | `BrowserMobilePhoneViewController.swift` 1671-1681, 1722-1739 | `PagePanel.kt` | apksim | done |
| PM-22 | Page Zoom has 11 steps: 50, 75, 85, 100, 115, 125, 150, 175, 200, 250, 300 percent. The buttons turn off at the ends. | `BrowserMobilePhoneViewController.swift` 21-22, 613-617, 1672-1674, 1741-1748 | `PagePanel.kt`, `PageCommands.kt` | apksim, unit test | done |
| PM-23 | Request Desktop Site or Request Mobile Site: toggles for the tab and closes the menu. | `BrowserMobilePhoneViewController.swift` 1583-1587 | `PageCommands.kt` | apksim | done |
| PM-24 | Site Settings row, shown when the page has a web host. | `BrowserMobilePhoneViewController.swift` 1608, 1682, 1695-1720 | `PagePanel.kt` | apksim | partial |
| PM-25 | Extensions row opens the extensions' actions for the page. Its Manage button closes the menu and opens Settings on Extensions. | `BrowserMobilePhoneViewController.swift` 1686-1693 | `PagePanel.kt` | apksim | partial |
| PM-26 | Summarize row closes the menu and opens the summary over the page. | `BrowserMobilePhoneViewController.swift` 1588-1599 | `PagePanel.kt` | apksim | partial |
| PM-27 | Translate row closes the menu and translates in place. | `BrowserMobilePhoneViewController.swift` 1600-1602 | `PageCommands.kt` | apksim | partial |
| PM-28 | Layout: address row 48 pt, tiles 80, option rows 49, 16 pt margins, column at most 601 wide and centered. | `BrowserMobilePagePanel.swift` 37-46 | `PagePanel.kt` | apksim | done |
| PM-29 | Display Options is closed by default; the app remembers whether it was left open. | `BrowserMobilePagePanel.swift` 50, 71, 589-608 | `PagePanel.kt` | apksim | done |
| PM-30 | Display Options order: Translate, Reader Mode, Page Zoom, Request Desktop or Mobile Site. | `BrowserMobilePagePanel.swift` 126-133 | `PagePanel.kt` | apksim | done |
| PM-31 | The second card holds Summarize, Site Settings and Extensions. | `BrowserMobilePagePanel.swift` 109-114, 177-202 | `PagePanel.kt` | apksim | done |
| PM-32 | With no address the capsule shows "Search or enter address". | `BrowserMobilePagePanel.swift` 337-342 | `PagePanel.kt` | apksim | partial |
| PM-33 | "Not Secure - " is 16 pt gray before a 17 pt medium host. A long host loses its start under a 16 pt fade; the warning always stays whole. | `BrowserMobilePagePanel.swift` 161-171, 489-515 | `PagePanel.kt` | apksim | done |
| PM-34 | While the page loads Reload turns into a cross labeled Stop Loading. | `BrowserMobilePagePanel.swift` 355-358 | `PagePanel.kt` | apksim | partial |
| PM-35 | Disabled tiles and rows draw at 0.45 opacity, Display Options too on a non-web page. | `BrowserMobilePagePanel.swift` 396-397, 453-454, 483-486 | `PagePanel.kt` | apksim | done |
| PM-36 | A pressed tile shrinks to 0.95 with its title in 0.07 s and gets 6 percent lighter; rows light up at once. | `BrowserMobilePagePanel.swift` 412-427, 645-649, 662-665 | `PagePanel.kt` | apksim | partial |
| PM-37 | On a translated page Translate reads View Original Site; in the reader Reader Mode reads Hide Reader Mode. | `BrowserMobilePagePanel.swift` 126-133 | `PageCommands.kt` | apksim | partial |
| PM-38 | The address capsule morphs from the bar with a small overshoot (keyframes at 0.30, 0.52 and 0.07). | `BrowserMobilePagePanel.swift` 300-320 | `PagePanel.kt`, `BarCapsule.kt` | apksim | partial |

## Search

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| SE-01 | Search opens on a critically damped 0.3 s spring; the New Tab capsule widens into the field. Its panel rests 301 pt above the keyboard, or at the top of the safe area on a short window. | `BrowserMobilePhoneViewController.swift` 1892-1913, 1968-1980 | `ui/shell/Panels.kt`, `ui/search/SearchPanel.kt` | apksim | done |
| SE-02 | The page behind search shrinks into a card: 10.5 pt side insets, 24 pt corners, dimmed by black 0.2. | `BrowserMobilePhoneViewController.swift` 1915-1966 | `ui/shell/Panels.kt`, `ui/shell/Cards.kt` | apksim | done |
| SE-03 | Before the first keyboard report the keyboard's top is assumed at 0.655 of the window height. | `BrowserMobilePhoneViewController.swift` 340-344 | `ui/shell/Panels.kt` | apksim | done |
| SE-04 | Search opened from the switcher rises over the cards, and closing it returns to them. | `BrowserMobilePhoneViewController.swift` 1839, 1411-1413 | `ui/shell/Panels.kt` | — | partial |
| SE-05 | Swipe up on the bar (outside the tab stack): the panel follows the finger one to one until its top is 13 pt above the keyboard's top, then resists (rubber band limit 300 pt). | `BrowserMobilePhoneViewController.swift` 3862-3876, 3900-3928 | `ui/shell/Panels.kt` | apksim: the swipe opens search; the resistance not measured | partial |
| SE-06 | Letting go of that swipe opens search when moving up faster than 400 pt/s, after 12 pt at over 100 pt/s, or after 50 pt unless the finger heads back down. | `BrowserMobilePhoneViewController.swift` 3894-3898 | `ui/shell/Panels.kt`, `ui/shell/Swipes.kt` | apksim, unit test | done |
| SE-07 | Drag the open panel down to close: it closes if the finger last moved down (6 pt of jitter ignored) or faster than 500 pt/s. Otherwise it springs back in 0.32 s. | `BrowserMobilePhoneViewController.swift` 3937-3998 | `ui/shell/PanelSurface.kt` | unit test; the drag not tried | partial |
| SE-08 | Dragging the suggestions past their top moves the panel; the finger takes the keyboard along once it reaches it, and search folds into the bar with the keyboard (0.26 s spring at the finger's speed). | `BrowserMobilePhoneViewController.swift` 1443-1451, 1993-2004, 2040-2094 | `ui/shell/PanelSurface.kt`, `ui/search/SuggestionList.kt` | — | partial |
| SE-09 | A lifted panel shows more rows: its list always reaches down to the keyboard. | `BrowserMobilePhoneViewController.swift` 2132-2139 | `ui/shell/Panels.kt` | — | partial |
| SE-10 | Search closes when the field loses focus and the keyboard goes while the app is in front and nothing covers it. With a hardware keyboard it stays, at the bottom of the window. | `BrowserMobilePhoneViewController.swift` 2005-2022 | `ui/shell/Panels.kt` | — | partial |
| SE-11 | On return to the app with search open, the field takes focus again. | `BrowserMobilePhoneViewController.swift` 3441-3448 | `ui/shell/Panels.kt`, `ui/shell/BrowserWindow.kt` | — | partial |
| SE-12 | Text typed for a new tab is kept and comes back selected the next time search opens for a new tab, until the app goes to the background. | `BrowserMobilePhoneViewController.swift` 243-245, 1874, 2414-2420, 3450-3454 | `SearchPanel.kt` | apksim | done |
| SE-13 | Submitting from the page's address loads in the current tab, unless the search is private and the tab is not (or the reverse): then it opens a new tab. | `BrowserMobilePhoneViewController.swift` 2178-2195 | `ui/shell/Panels.kt` | — | partial |
| SE-14 | New tab from search: keyboard goes at once, the panel flies up 400 pt in 0.24 s, the screen darkens to 0.7 in 0.17 s, the page rises 106 pt on a 0.7 s spring, the bar comes up 0.53 s later in 0.1 s. | `BrowserMobilePhoneViewController.swift` 2197-2201, 2266-2349 | `ui/shell/Panels.kt`, `ui/shell/Flights.kt` | apksim: the new tab opens; times not measured | partial |
| SE-15 | Suggestion candidates: the current tab first, then open tabs from the top of the stack, then Favorites and pinned tabs of all Spaces not already open. Private tabs, blank pages and removed suggestions are left out. | `BrowserMobilePhoneViewController.swift` 2141-2164 | `BrowserWorkspace.kt`, `SearchSuggestions.kt`, `BrowserWorkspace.kt`, `SearchList.kt` | apksim, unit test | done |
| SE-16 | A tab candidate shows where it is: "Tab", "Favorites in Space", "Pinned in Space" or "Today in Space". | `BrowserMobilePhoneViewController.swift` 2166-2176 | `BrowserWorkspace.kt`, `SearchList.kt` | apksim, unit test | done |
| SE-17 | Choosing a tab suggestion switches to the open tab, or opens the Space tab's address as a mobile tab. | `BrowserMobilePhoneViewController.swift` 2422-2437 | `BrowserWorkspace.kt`, `SearchPanel.kt` | apksim, unit test | partial |
| SE-18 | Removing a suggestion hides that page from suggestions for good and refreshes the list. | `BrowserMobilePhoneViewController.swift` 1862-1866 | `SearchPanel.kt` | apksim | done |
| SE-19 | A dictation error shows as a toast over the search panel. | `BrowserMobilePhoneViewController.swift` 1870-1873 | `ui/ai/DictationButton.kt`, `ui/search/SearchField.kt`, `SearchPanel.kt` | — | partial |
| SE-20 | Auto-open: a cold launch opens search over the last tab when Auto-Open Keyboard is on (default), and always when there is no page. Not after a link from another app or a widget link. | `BrowserMobilePhoneViewController.swift` 686-699 | `ui/shell/BrowserWindow.kt` | apksim: a cold start, a start by a link; the widget not tried | partial |
| SE-21 | Asking the AI from search needs a ChatGPT sign-in; without it the sign-in sheet opens and the question continues after it. | `BrowserMobilePhoneViewController.swift` 2353-2367 | `ui/ai/AiSetup.kt`, `ui/ai/AiProvidersScreen.kt`, `SearchPanel.kt` | — | partial |
| SE-22 | The field is 46 pt high, 17 from the panel's top, at most 492 wide. | `BrowserMobileSearchPanel.swift` 168-182 | `SearchField.kt` | apksim | done |
| SE-23 | Suggestion rows are 56 pt high, 44 in a short window; icon 20, title 17 pt, subtitle 13. | `BrowserMobileSearchPanel.swift` 174-176, 315-317 | `SuggestionList.kt` | apksim | done |
| SE-24 | The field shows "Search…", uses a web search keyboard and turns autocorrect, capitals, smart quotes and spelling off. Go is off while it is empty. | `BrowserMobileSearchPanel.swift` 330-354 | `AddressField.kt` | apksim | done |
| SE-25 | Opening search over an address selects all of its text. | `BrowserMobileSearchPanel.swift` 563-568 | `AddressField.kt` | apksim | done |
| SE-26 | Clear button: takes the place of the microphone and the Incognito eyes as soon as there is text. | `BrowserMobileSearchPanel.swift` 741-749, 795-810, 1018-1024 | `SearchField.kt` | apksim | done |
| SE-27 | Microphone in the field starts and stops dictation; it is red while listening and the words go after what was typed. | `BrowserMobileSearchPanel.swift` 729, 1026-1038 | `ui/ai/DictationButton.kt`, `ui/search/SearchField.kt`, `SearchField.kt`, `DictationButton.kt` | — | partial |
| SE-28 | Dictation takes the keyboard's current language and stops when the app goes to the background. | `BrowserMobileSearchPanel.swift` 403-405, 1037 | `ui/ai/Microphone.kt`, `ui/ai/DictationButton.kt`, `SearchField.kt`, `DictationButton.kt` | — | partial |
| SE-29 | In a suggested search the part already typed is dimmed to 0.5. | `BrowserMobileSearchPanel.swift` 108-126 | `SuggestionList.kt` | apksim | done |
| SE-30 | Wheel: suggestions scroll through the field. Each row that reaches it puts its text there with a selection tick, the list settles on a row, and scrolling back to the top restores what was typed. | `BrowserMobileSearchPanel.swift` 269-280, 844-930, 1045-1051 | `SearchPanel.kt`, `SuggestionList.kt` | apksim, unit test | partial |
| SE-31 | Editing text the wheel put in the field makes it the typed text. | `BrowserMobileSearchPanel.swift` 604-648, 1045-1051 | `SearchPanel.kt` | — | partial |
| SE-32 | Go on an unedited tab row switches to that tab. | `BrowserMobileSearchPanel.swift` 585-590 | `SearchPanel.kt` | — | partial |
| SE-33 | A tab row puts its address without the scheme in the field. | `BrowserMobileSearchPanel.swift` 493-506 | `SearchPanel.kt` | apksim | done |
| SE-34 | Holding a suggested search gives a light haptic and fills the field with it to go on typing. | `BrowserMobileSearchPanel.swift` 386-389, 945-962 | `SearchPanel.kt` | apksim | done |
| SE-35 | Long press on a tab suggestion opens a menu titled with its address: Remove Suggestion. | `BrowserMobileSearchPanel.swift` 676-691 | `SearchPanel.kt` | apksim | done |
| SE-36 | The first search row has a pill "Ask {assistant}": tapping that row asks the AI while Go searches the web. | `BrowserMobileSearchPanel.swift` 110-141, 300-302, 594-600, 970-982 | `SearchPanel.kt`, `SearchList.kt` | apksim, unit test | partial |
| SE-37 | With Ask AI First on, Go asks the AI, the first row names the search engine and searches the web, and the other search rows ask the AI. | `BrowserMobileSearchPanel.swift` 594-600, 659-669, 970-982 | `SearchPanel.kt` | — | partial |
| SE-38 | Site search: typing a site's shortcut, or 2 or more letters of its name, puts "Search {site}" first with "Tap or press space twice". | `BrowserMobileSearchPanel.swift` 186-191, 984-986, 1053-1059 | `SearchList.kt` | apksim, unit test | done |
| SE-39 | Site search is accepted by a tap, the Tab key or two spaces; a ". " the keyboard makes of two spaces counts. | `BrowserMobileSearchPanel.swift` 984-986, 1053-1059 | `SearchPanel.kt` | apksim | partial |
| SE-40 | A chosen site shows as a colored chip "Name ×". A tap on it, or Delete in an empty field, removes it. The chip springs in 0.32 s with 0.15 bounce, or at once with Reduce Motion. | `BrowserMobileSearchPanel.swift` 712-723, 988-1016 | `SearchField.kt` | apksim | partial |
| SE-41 | Search engine suggestions are asked only when the engine is Google, outside Incognito and site search, and with Ask AI First off. | `BrowserMobileSearchPanel.swift` 1067-1081 | `SearchPanel.kt` | apksim | partial |
| SE-42 | The address completes inline only while typing forward at the end of the text, never after Delete or during input method composition. | `BrowserMobileSearchPanel.swift` 1064-1096 | `AddressField.kt` | apksim | done |
| SE-43 | Go does nothing during input method composition. | `BrowserMobileSearchPanel.swift` 579-583 | `AddressField.kt` | apksim | done |
| SE-44 | Dragging the list pulls the keyboard down with the finger. | `BrowserMobileSearchPanel.swift` 367-371, 609-655 | `SuggestionList.kt` | — | partial |
| SE-45 | A pressed row gets a plate inset 10 by 2 pt with 12 pt corners. | `BrowserMobileSearchPanel.swift` 15-38 | `SuggestionList.kt` | — | partial |
| SE-46 | An empty field lists the tabs, most recent first, at most 8; tabs on one page are listed once whatever their scheme, `www.` or fragment. | `BrowserMobileSearchSuggestions.swift` 7-9, 44-53 | `SearchList.kt` | apksim, unit test | done |
| SE-47 | Typed text lists, in order: the site it completes to (or itself when it looks like an address), a web search, matching tabs by title or address, engine suggestions. At most 8 rows, and at most 3 tabs when there are engine suggestions. | `BrowserMobileSearchSuggestions.swift` 7-9, 44-53 | `SearchList.kt` | apksim, unit test | done |
| SE-48 | The completed site row is titled with the name before the top-level domain, capitalized. | `BrowserMobileSearchSuggestions.swift` 44-53 | `SearchList.kt` | apksim, unit test | done |
| SE-49 | A site search shows its one row only. | `BrowserMobileSearchSuggestions.swift` 54-70 | `SearchList.kt` | apksim, unit test | done |
| SE-50 | The Ask AI pill shows only when the first row is a web search. | `BrowserMobileSearchSuggestions.swift` 89-94 | `SearchList.kt` | apksim, unit test | done |
| SE-51 | The last 500 removed suggestions are kept and also never complete inline. | `BrowserMobileSearchSuggestions.swift` 118-131 | `SearchSuggestions.kt` | unit test | partial |
| SE-52 | Search engine suggestions wait 80 ms after the last key; a newer query cancels the older one; at most 8 come back. | `BrowserMobileWebSuggestions.swift` 7-12, 46-72 | `WebSuggestions.kt` | apksim, unit test | done |
| SE-53 | Inline completion sits on a blue plate without a caret. The next key replaces it, Delete removes only it, Go, a tap or moving the caret accepts it, paste replaces it. | `BrowserMobileCompletingField.swift` 5-27, 70-136, 167-209 | `AddressField.kt` | apksim, unit test | done |
| SE-54 | Site search catalog: custom sites first, then the built-in ones by name, minus the hidden ones. | `BrowserMobileSiteSearch.swift` 6-84 | `SiteSearches.kt`, `SiteSearchScreen.kt` | apksim, unit test | done |

## Tab switcher

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| SW-01 | Opening: the live page shrinks into its card on a critically damped 0.18 s spring and the other cards fly out of the tab stack in 0.26 s, landing on the previous tab. | `BrowserMobilePhoneViewController.swift` 2567-2735 | `ui/switcher/TabSwitcher.kt`, `ui/shell/Switching.kt` | apksim | done |
| SW-02 | In the switcher the tab stack and chevron crossfade into Spaces and Settings (0.2 s); New Tab stays. | `BrowserMobilePhoneViewController.swift` 487-488, 2694-2699 | `ui/shell/Switching.kt`, `ui/shell/BarView.kt` | apksim | done |
| SW-03 | Tap a card: it grows to full screen on a critically damped 0.26 s spring, the rest of the row zooming out past the sides. | `BrowserMobilePhoneViewController.swift` 2841-2913 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-04 | Tap between cards, or choose the open tab: the open tab grows back and the others fly into the tab stack (0.26 s). | `BrowserMobilePhoneViewController.swift` 2915-2957 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-05 | Closing a card drops its picture and archives a regular tab. Closing the last one closes the switcher and opens search. | `BrowserMobilePhoneViewController.swift` 2812-2823 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-06 | Card menu: Pin or Unpin (current Space), for regular web pages. | `BrowserMobilePhoneViewController.swift` 2742-2760 | `ui/switcher/TabMenu.kt` | apksim | done |
| SW-07 | Card menu: Share, for web pages. | `BrowserMobilePhoneViewController.swift` 2761-2770 | `ui/switcher/TabMenu.kt` | apksim: the link leaves the app; the system's sheet not seen | done |
| SW-08 | Card menu: Copy Link, for web pages. | `BrowserMobilePhoneViewController.swift` 2771-2773 | `ui/switcher/TabMenu.kt` | apksim | done |
| SW-09 | Card menu: Duplicate Tab opens the copy with the same picture. | `BrowserMobilePhoneViewController.swift` 2776-2787 | `ui/switcher/TabMenu.kt`, `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-10 | Card menu: Close Tab (destructive). | `BrowserMobilePhoneViewController.swift` 2788-2795 | `ui/switcher/TabMenu.kt` | apksim | done |
| SW-11 | A card whose page failed is titled "Cannot Load Page"; a chat uses its own title; a user rename wins. Android does not know a tab renamed on another device yet. | `BrowserMobilePhoneViewController.swift` 2556-2565 | `ui/switcher/TabSwitcher.kt` | apksim: a failed page and a chat; a renamed tab does not keep its name | partial |
| SW-12 | Pinch in on a page that is not zoomed opens the switcher with the page tracking the fingers; the bar fades out in 0.12 s. Pages that forbid zoom are left alone. | `BrowserMobilePhoneViewController.swift` 2454-2466, 2605-2623, 3735-3745 | `ui/shell/Switching.kt`, `ui/switcher/TabSwitcher.kt` | apksim; a page that forbids zoom not tried | partial |
| SW-13 | Letting go of a page pinch lands in the switcher (0.35 s), back on the page, or on a neighbor tab (0.54 s, cubic (0.16, 0.78, 0.29, 1)). | `BrowserMobilePhoneViewController.swift` 2496-2541 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabPinch.kt` | apksim, unit test | done |
| SW-14 | In the switcher, pinch in on the cards turns them into the grid, pinch out on the grid turns it into cards. Past half way it commits, gives a light haptic at 0.55 and saves the layout. | `BrowserMobilePhoneViewController.swift` 2457-2462, 2481-2490, 3738 | `ui/switcher/TabSwitcher.kt` | apksim; the haptic not felt | partial |
| SW-15 | Changing Tab Layout in Settings switches an open switcher in place. | `BrowserMobilePhoneViewController.swift` 2441-2452 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-16 | With Reduce Motion on, page zoom transitions take no time. | `BrowserMobilePhoneViewController.swift` 2509-2520, 2615-2616 | `ui/switcher/Glide.kt`, `ui/kit/Spring.kt` | apksim | done |
| SW-17 | Two layouts: Tab Cards, an overlapping row with the newest on the right and on top, and Grid. | `BrowserMobileTabSwitcherView.swift` 8-12; `BrowserMobileTabLayout.swift` 7-37 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabPlaces.kt` | apksim | done |
| SW-18 | Default layout: Tab Cards on a phone, Grid on a tablet or foldable. Folded and open displays share the choice; window size never changes it. | `BrowserMobileTabLayout.swift` 12-24, 43-49 | `data/Settings.kt`, `ui/switcher/TabSwitcher.kt` | apksim: phone and tablet | done |
| SW-19 | Row geometry in shares of the width: 0.495 to the next card, 0.18 to the older one, card height 0.65 of the window, corners 26 pt. The focused card is centered at either end of the row and sits at 0.211 between them. | `BrowserMobileTabSwitcherView.swift` 23-34, 609-639 | `ui/switcher/TabPlaces.kt` | apksim, unit test | done |
| SW-20 | Older cards shrink a little behind the focused one and darken by 0.17 a step, at most two steps. | `BrowserMobileTabSwitcherView.swift` 206-211, 537 | `ui/switcher/TabPlaces.kt` | apksim | done |
| SW-21 | The row moves one card for 0.345 of the width of finger travel. | `BrowserMobileTabSwitcherView.swift` 25-28, 175-176 | `ui/switcher/TabTouch.kt`, `ui/switcher/Scroll.kt` | apksim | done |
| SW-22 | A flick carries the row 0.14 s at its speed, always at least one card; a slow drag settles on the nearest. It closes on the target exponentially (rate 10.7 per second). | `BrowserMobileTabSwitcherView.swift` 37-40, 561-585, 657-686 | `ui/switcher/Scroll.kt` | apksim, unit test | done |
| SW-23 | Past either end the row bounces back. | `BrowserMobileTabSwitcherView.swift` 578-582 | `ui/switcher/Scroll.kt` | apksim | done |
| SW-24 | Flick a card up to close it: past 0.3 of its height or faster than 500 pt/s. It flies off the top and the row closes the gap on one critically damped 0.3 s spring; the older tab takes the middle. Android offers Undo in a toast. | `BrowserMobileTabSwitcherView.swift` 34-36, 814-880 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabTouch.kt` | apksim | done |
| SW-25 | A card pulled down gives harder the further it goes, never past 175 pt, and springs back in 0.29 s with 0.1 bounce at the finger's speed. | `BrowserMobileTabSwitcherView.swift` 213-217, 824-836 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabTouch.kt` | apksim | done |
| SW-26 | Grid: 2 to 5 columns, one per 290 pt of width; a foldable has 2, or 3 open. Gaps are 12 pt, 24 from 600 pt of width. One tab takes at most 0.67 of the width. On Android no tile crosses a half folded hinge. | `BrowserMobileTabLayout.swift` 70-95 | `ui/switcher/TabPlaces.kt` | apksim, unit test | done |
| SW-27 | Grid tile height is the window's proportion held between 0.72 and 1.4 of its width; on a narrow window two rows always fit. Corners 16 pt, 50 pt of caption room. | `BrowserMobileTabLayout.swift` 61, 79-83; `BrowserMobileTabSwitcherView.swift` 981 | `ui/switcher/TabPlaces.kt` | apksim, unit test | done |
| SW-28 | The grid opens scrolled to the focused tab. | `BrowserMobileTabSwitcherView.swift` 168-171, 601-607 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-29 | Grid tile cross (27 pt, a 44 pt touch area in the top right corner) closes the tab: the tile shrinks to 0.8 and fades in 0.28 s while the others close up in 0.34 s. | `BrowserMobileTabSwitcherView.swift` 713-716, 722-760, 1076 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabTouch.kt` | apksim | done |
| SW-30 | Swipe a grid tile left to close it: past 0.35 of its width or faster than 500 pt/s. The tile lifts to 1.09 in 0.13 s; to the right it resists; let go short it returns in 0.42 s. | `BrowserMobileTabSwitcherView.swift` 219-227, 762-794 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabTouch.kt` | apksim | done |
| SW-31 | Long press on a grid tile opens the tab's menu with a preview of the page, at most 390 by 440 pt. A tap on the preview opens the tab. The cards layout has no such menu. Android has it in both layouts, adds Close Other Tabs and Close All Tabs, and puts the menu beside the tile on a wide window. | `BrowserMobileTabSwitcherView.swift` 1227-1256, 1295-1301 | `ui/switcher/TabSwitcher.kt`, `ui/switcher/TabMenu.kt` | apksim | done |
| SW-32 | A card's site icon (20 pt) and title (12 pt medium) sit 29 pt above it, centered in the grid. A title is cut 4 pt short of the next card. | `BrowserMobileTabSwitcherView.swift` 1067-1088 | `ui/switcher/TabCard.kt` | apksim | done |
| SW-33 | A tab without a title shows its host, or "New Tab". | `BrowserMobileTabSwitcherView.swift` 1107-1112 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-34 | A card without a picture is white with the site icon, or a globe, 48 pt. A site without an icon gets a faint square beside the title. | `BrowserMobileTabSwitcherView.swift` 1158-1169, 1176-1181, 1195 | `ui/switcher/TabCard.kt` | apksim | done |
| SW-35 | A chat tab's card shows a chat bubble icon. | `BrowserMobileTabSwitcherView.swift` 1158-1164 | `ui/switcher/TabCard.kt` | apksim | done |
| SW-36 | In landscape the page picture loses the parts under the side insets as the card shrinks. | `BrowserMobileTabSwitcherView.swift` 888-896, 1183-1212 | `ui/switcher/TabCard.kt` | apksim: landscape without side insets | partial |
| SW-37 | Turning the device keeps the same card in the middle. | `BrowserMobileTabSwitcherView.swift` 153-182 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-38 | Closing the last grid tile tears the switcher down after the tile's flight. | `BrowserMobileTabSwitcherView.swift` 754-759 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-39 | Page pinch: holding still for 0.5 s between 0.24 and 0.65 of the way, or moving sideways, brings the neighbor pages in beside the page. Past 0.66 they leave again. | `BrowserMobileTabLayout.swift` 161-218 | `ui/switcher/TabPinch.kt` | apksim, unit test | done |
| SW-40 | Page pinch lands in the switcher from 0.4 of the way, or on a neighbor when moved sideways past 0.42 of a page before 0.66. | `BrowserMobileTabLayout.swift` 150-158 | `ui/switcher/TabPinch.kt` | apksim, unit test | done |
| SW-41 | During a page pinch the grid behind blurs and grows by 8.5 percent; no blur with Reduce Motion or Reduce Transparency. | `BrowserMobileTabSwitcherView.swift` 275-291, 360-368 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-42 | Layout pinch scales the cards up to 0.36 larger or 0.32 smaller with rising resistance around the fingers, then springs in 0.32 s. | `BrowserMobileTabSwitcherView.swift` 229-273 | `ui/switcher/TabSwitcher.kt` | apksim | done |
| SW-43 | The switcher keeps its order: new tabs at the end. With "move recent" on the chosen tab moves to the end. | `BrowserMobileWorkspace.swift` 41-66, 857-889 | `BrowserWorkspace.kt` | unit test | partial |
| SW-44 | Duplicate Tab opens the same address again, private if the tab was. A chat is copied with its messages. | `BrowserMobileWorkspace.swift` 273-293 | `BrowserWorkspace.kt`; chats: `ChatThread.kt` | unit test | partial |

## Moving between tabs

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| MV-01 | Swipe the bar right: previous tab in switcher order. The page follows on a critically damped spring (angular frequency 14) and past 52 pt snaps with a light haptic into a row of cards (0.3 s). | `BrowserMobilePhoneViewController.swift` 3701-3702, 3729-3732, 3847-3853, 4358-4400 | `ui/shell/TabSwipe.kt`, `ui/shell/Swipes.kt` | unit test, apksim | done |
| MV-02 | Swipe the bar left: next tab, whose card comes in from the right. On the newest tab the page only rubber-bands. | `BrowserMobilePhoneViewController.swift` 4009-4024, 4060-4065, 4329-4352 | `ui/shell/TabSwipe.kt`, `ui/shell/Swipes.kt` | unit test, apksim | done |
| MV-03 | The bar swipe lands past 0.3 of the width or faster than 400 pt/s: 0.2 s spring. Otherwise it springs back in 0.32 s (0.28 s, bounce 0.1, with no tab that way). | `BrowserMobilePhoneViewController.swift` 4109-4112, 4130-4145 | `ui/shell/TabSwipe.kt`, `ui/shell/Swipes.kt` | unit test, apksim | done |
| MV-04 | A sideways swipe does not reorder tabs. The tab left behind keeps its place in the row. | `BrowserMobilePhoneViewController.swift` 4188-4196 | `ui/shell/Swipes.kt` | — | partial |
| MV-05 | Swipe up from the tab stack: the previous tab's card comes out of the stack at up to 0.4 of the screen width while the page shrinks (380 pt of travel). Let go past 40 pt without heading down, it lands on that tab. | `BrowserMobilePhoneViewController.swift` 3716-3728, 4113-4117, 4489-4543 | `ui/shell/TabSwipe.kt`, `ui/shell/Swipes.kt` | unit test, apksim | done |
| MV-06 | Swipe in from the left edge on a page with no history closes the tab and moves to the previous one. The page follows 0.11 of the finger up to 76 pt, then snaps into the row with a light haptic (0.25 s). On Android this conflicts with system Back: Back takes the left edge, so the closing gesture moves elsewhere (bar). | `BrowserMobilePhoneViewController.swift` 3703-3708, 3804-3817, 3825-3845 | `ui/shell/WindowBack.kt`, `ui/shell/Swipes.kt` | apksim: Back closes a tab a link opened; the progress of the gesture not seen | partial |
| MV-07 | That edge swipe lands only past half of the width, and not when flicked back faster than 300 pt/s. | `BrowserMobilePhoneViewController.swift` 4080-4084 | `ui/shell/WindowBack.kt`, `ui/shell/Swipes.kt` | apksim: Back closes a tab a link opened; the progress of the gesture not seen | partial |
| MV-08 | The only tab closes the same way onto the home. The oldest of several tabs ignores the edge swipe. | `BrowserMobilePhoneViewController.swift` 4073-4078, 4163-4166 | `ui/shell/WindowBack.kt` | —; the only tab stays and Back leaves the app | n/a: Back |
| MV-09 | Swipe in from the right edge on a page with nothing ahead brings back the tab the left-edge swipe closed, while its neighbor still shows. Works repeatedly, last closed first. | `BrowserMobilePhoneViewController.swift` 278-280, 3819-3823, 4181-4187 | — | the right edge is Back's too; closed tabs come back from the toast and the archive | n/a: Back |
| MV-10 | A closed tab brought back takes its last picture with it. | `BrowserMobilePhoneViewController.swift` 4172-4186 | — | the right edge is Back's too; closed tabs come back from the toast and the archive | n/a: Back |
| MV-11 | Row cards: top 62 pt, 20 pt above the bar, 30 pt apart, 34 pt corners. | `BrowserMobilePhoneViewController.swift` 3709-3714, 4402-4420 | `ui/shell/TabSwipe.kt`, `ui/shell/Cards.kt` | apksim | done |
| MV-12 | The bar and status colors change to the incoming tab's when the finger lifts. | `BrowserMobilePhoneViewController.swift` 4124-4129 | `ui/shell/Swipes.kt` | — | partial |
| MV-13 | Closing the current tab selects the most recently used other tab, else the one at its place. | `BrowserMobileWorkspace.swift` 996-1000, 1170-1176 | `BrowserWorkspace.kt` | unit test | partial |

## Spaces

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| SP-01 | The Spaces sheet is full height, dark, 40 pt corners, with a Close button. Choosing a tab dismisses it and opens the tab. | `BrowserMobilePhoneViewController.swift` 3135-3161 | `spaces/SpacesScreen.kt`, `kit/Sheet.kt` | apksim, gallery; the empty sheet also in the app | partial |
| SP-02 | The sheet is dark gray (white 0.2). Rows are 56 pt high and each folder level indents by 20 pt. | `BrowserMobileTabsViewController.swift` 107-109, 854-863 | `spaces/SpacePage.kt` | apksim, gallery | done |
| SP-03 | Sections in order: Favorites, Pinned with its folder tree, Today. A 21 pt divider separates pinned from Today when both have rows. | `BrowserMobileTabsViewController.swift` 199-202, 310-330 | `spaces/SpacePage.kt` | apksim, gallery | done |
| SP-04 | Tapping a tab opens it as a tab of this device. The Space keeps its own tab. | `BrowserMobileTabsViewController.swift` 342-353 | `spaces/SpacesScreen.kt`, `BrowserWorkspace.kt` | unit test; apksim, gallery | done |
| SP-05 | Tapping a folder opens or closes it: 0.25 s to open (curve 0.25, 0.1, 0.25, 1), 0.2 s to close (curve 0, 0, 0.58, 1). | `BrowserMobileTabsViewController.swift` 66-86, 354-362 | `spaces/SpacePage.kt` | apksim, gallery; timing not measured | done |
| SP-06 | The row with the open tab's address has a white 0.08 plate with 12 pt corners. | `BrowserMobileTabsViewController.swift` 834-842, 1302-1311 | `spaces/SpacePage.kt` | apksim, gallery | done |
| SP-07 | Row icon is 22 pt: the site icon, a globe without one, an exclamation mark for a tab that failed to load. | `BrowserMobileTabsViewController.swift` 1228-1265, 1312-1325 | `spaces/SpacePage.kt` | apksim, gallery: site icons; the failed mark not seen | partial |
| SP-08 | Row title is the name the person gave, else the page title, else the host, else "New Tab". | `BrowserMobileTabsViewController.swift` 1871-1881 | `spaces/SpacePage.kt`, `Sidebar.kt` | apksim, gallery | done |
| SP-09 | A folder with its own symbol shows it. Others show a drawn 17 pt folder that swings open in 3D over 0.25 s. | `BrowserMobileFolderIconView.swift` 11, 22-34, 163-190; `BrowserMobileTabsViewController.swift` 1228-1265 | `spaces/FolderIcon.kt` | apksim, gallery; a folder with its own symbol not seen | partial |
| SP-10 | Empty state: "No Spaces Yet" with "Sign in to sync Spaces from your Mac, or choose New Space from the Spaces button above." | `BrowserMobileTabsViewController.swift` 439-463 | `spaces/SpacesScreen.kt` | apksim, gallery and app | done |
| SP-11 | Tab menu: Pin or Unpin. Not offered for a favorite. | `BrowserMobileTabsViewController.swift` 678-688 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-12 | Tab menu: Add to Favorites or Remove from Favorites. | `BrowserMobileTabsViewController.swift` 689-701 | `spaces/SpaceMenus.kt` | apksim, gallery: Add; Remove only in the menu | partial |
| SP-13 | Tab menu: Rename. An empty name brings the page title back. | `BrowserMobileTabsViewController.swift` 702-715 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-14 | Tab menu: Move To lists every Space with Pinned, Today and each folder as an "A / B" path. | `BrowserMobileTabsViewController.swift` 716, 2004-2064 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-15 | Tab menu: Close Tab on a Today tab archives it on this device. | `BrowserMobileTabsViewController.swift` 717-723, 1883-1898 | `spaces/SpaceMenus.kt`, `Sidebar.kt` | unit test | partial |
| SP-16 | Tab menu: Remove on a pinned tab or favorite is destructive and removes it on every synced computer. | `BrowserMobileTabsViewController.swift` 717-723, 1883-1898 | `spaces/SpaceMenus.kt` | apksim, gallery: the menu item only | partial |
| SP-17 | While the profile cannot be edited, menu items are disabled. With no profile only Close Tab is offered. | `BrowserMobileTabsViewController.swift` 669-675 | `spaces/SpaceMenus.kt` | — | partial |
| SP-18 | Folder menu: Rename. | `BrowserMobileTabsViewController.swift` 732-746 | `spaces/SpaceMenus.kt` | apksim, gallery: the menu item; the same prompt as the others | partial |
| SP-19 | Folder menu: New Folder makes a nested folder. | `BrowserMobileTabsViewController.swift` 747-754 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-20 | Folder menu: Move To, without Today and without the folder's own descendants. | `BrowserMobileTabsViewController.swift` 755, 2004-2064 | `spaces/SpaceMenus.kt` | apksim, gallery: the menu item only | partial |
| SP-21 | Folder menu: Delete Folder and Contents, behind a confirmation alert. | `BrowserMobileTabsViewController.swift` 756-766, 2092-2106 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-22 | The Space's name (22 pt bold) is a button that opens the Space menu. | `BrowserMobileTabsViewController.swift` 1900-1948 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-23 | Space menu: the list of Spaces with a check on the current one. Left out on a foldable. Android leaves it out where the Space strip is a rail. | `BrowserMobileTabsViewController.swift` 1900-1912 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-24 | Space menu: New Space. | `BrowserMobileTabsViewController.swift` 1914-1926 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-25 | Space menu: Rename Space. | `BrowserMobileTabsViewController.swift` 1927-1941 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-26 | Space menu: New Folder in the current Space. | `BrowserMobileTabsViewController.swift` 1942-1948 | `spaces/SpaceMenus.kt` | apksim, gallery: the menu item; the same prompt as the others | partial |
| SP-27 | Space menu: Delete Space, disabled for the last one. The alert says pinned tabs, folders and Today tabs go and Favorites stay. The neighbor Space opens next. | `BrowserMobileTabsViewController.swift` 1950-1995 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-28 | Name prompts are an alert with a text field, Cancel and Save. Names are trimmed; an empty name is ignored except for a tab. | `BrowserMobileTabsViewController.swift` 2072-2090 | `spaces/SpaceMenus.kt` | apksim, gallery | done |
| SP-29 | Swiping sideways changes the Space. It needs two Spaces and a sideways speed over 1.2 times the vertical one. | `BrowserMobileTabsViewController.swift` 2112-2117 | `spaces/SpacePager.kt` | apksim, gallery, also right to left | done |
| SP-30 | Past the first or last Space the swipe rubber-bands (dimension 120). | `BrowserMobileTabsViewController.swift` 420-422, 921-932 | `spaces/SpacePager.kt` | — | partial |
| SP-31 | A swipe turns the page past half its width, counting 0.15 s of the release speed, one Space at a time. It lands on a critically damped 0.2 s spring. | `BrowserMobileTabsViewController.swift` 934-944, 999-1014 | `spaces/SpacePager.kt` | apksim, gallery, also right to left | done |
| SP-32 | While swiping, the title moves an eighth of the way and fades out by half a page. The strip highlights the nearest Space. | `BrowserMobileTabsViewController.swift` 1045-1055 | `spaces/SpacePager.kt` | apksim, gallery, also right to left | done |
| SP-33 | A Space opened by swipe or strip starts at the top of its list. | `BrowserMobileTabsViewController.swift` 1103-1105 | `spaces/SpacePager.kt` | apksim, gallery | partial |
| SP-34 | Long press lifts a tab or folder: hold for the menu, move for the drag. | `BrowserMobileTabsViewController.swift` 393-411 | `spaces/SpaceDrag.kt` | apksim, gallery, recorded | done |
| SP-35 | Dragging stays inside the app; nothing drops into other apps. | `BrowserMobileTabsViewController.swift` 541-542 | `spaces/SpaceDrag.kt` | apksim, gallery: the drag is drawn inside the sheet | done |
| SP-36 | While dragging, tapping other rows adds them to the drag, up to 1000. They keep the list's order and nested rows are not repeated. | `BrowserMobileTabsViewController.swift` 511-539; `BrowserMobileSidebarDragSession.swift` 1-133; `BrowserMobileSidebarDrop.swift` 1-110 | `spaces/SpaceDrag.kt` | apksim, gallery, recorded | done |
| SP-37 | Drop before or after a row (its upper or lower quarter) or into a folder (its middle half). | `BrowserMobileTabsViewController.swift` 1532-1566 | `spaces/SpaceDrag.kt` | apksim, gallery, recorded | done |
| SP-38 | Drop into an empty section. | `BrowserMobileTabsViewController.swift` 1568-1598 | `spaces/SpaceDrag.kt` | — | partial |
| SP-39 | The drop place is a 2 pt blue line; a target folder gets a blue 0.16 tint. | `BrowserMobileTabsViewController.swift` 603-627 | `spaces/SpaceDrag.kt` | apksim, gallery, recorded | done |
| SP-40 | Holding a drag over a closed folder for 600 ms opens it for the drag. If the list is busy it retries every 50 ms, ten times. | `BrowserMobileTabsViewController.swift` 1401-1461; `BrowserMobileSidebarHoverScheduler.swift` 1-38 | `spaces/SpaceDrag.kt` | apksim, gallery, recorded | done |
| SP-41 | Escape cancels a drag. Back does it on Android. | `BrowserMobileTabsViewController.swift` 121-131, 1639-1647 | `spaces/SpaceDrag.kt` | apksim, gallery | done |
| SP-42 | A drag ends when its window goes to the background or closes. | `BrowserMobileTabsViewController.swift` 792-808, 1614-1627 | `spaces/SpaceDrag.kt` | — | partial |
| SP-43 | The list does not change under a drag; sync updates show when it ends. | `BrowserMobileTabsViewController.swift` 424-438 | `spaces/SpaceDrag.kt` | — | partial |
| SP-44 | Space strip at the sheet's bottom: 62 pt high, 16 pt side margins, bottom margin of the larger of 15 pt and the safe area minus 13. Hidden with fewer than two Spaces. Android keeps it 4 dp clear of the navigation bar. | `BrowserMobileTabsViewController.swift` 810-832; `BrowserMobileSpaceBar.swift` 72, 230-238 | `spaces/SpaceStrip.kt`, `spaces/SpacesLayout.kt` | apksim, gallery | done |
| SP-45 | Strip buttons show the Space's symbol (22 pt) and name (10 pt), 54 to 78 pt apart. | `BrowserMobileSpaceBar.swift` 12-27, 59-69 | `spaces/SpaceStrip.kt` | apksim, gallery | done |
| SP-46 | The chosen Space sits under a glass lens. Pressing lifts the lens in 0.25 s and it stays up at least 0.22 s. Android draws its own lens. | `BrowserMobileSpaceBar.swift` 194-215, 247-290; `BrowserMobileSpaceLens.swift` 216-270 | `spaces/SpaceStrip.kt` | apksim, gallery; the 0.22 s not measured | done |
| SP-47 | Dragging along the strip moves the lens from Space to Space after 4 pt; letting go opens the one under it. | `BrowserMobileSpaceBar.swift` 268-289 | `spaces/SpaceStrip.kt` | apksim, gallery | done |
| SP-48 | Spaces that do not fit go under a More button with a menu. If the current Space is there, the button turns blue and shows its symbol. | `BrowserMobileSpaceBar.swift` 59-69, 292-314 | `spaces/SpaceStrip.kt` | apksim, gallery | done |
| SP-49 | Icons come from the Space's symbol name. Android needs a map from SF Symbols to its own icons, since the names sync from the Mac. | `BrowserMobileSpaceBar.swift` 15-18 | `spaces/SpaceStrip.kt`, `kit/Symbol.kt` | apksim, gallery; emoji icons not seen | partial |
| SP-50 | Opening a Space's tab whose address is already open selects the open one. | `BrowserMobileWorkspace.swift` 391-410 | `BrowserWorkspace.kt` | unit test | partial |
| SP-51 | Loading a page updates the title of the Space's tabs with the same address. | `BrowserMobileWorkspace.swift` 1253-1262 | `Sidebar.kt`, `BrowserWorkspace.kt` | unit test | partial |
| SP-52 | New Space gets the globe symbol. | `BrowserMobileProfileDocument.swift` 440-443 | `spaces/SpaceMenus.kt`, `BrowserWorkspace.kt` | unit test; apksim, gallery | done |
| SP-53 | A folder's open or closed state is kept on this device and is not synced. | `BrowserMobileProfileDocument.swift` 532-548 | `Sidebar.kt` | unit test | partial |

## Archive

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| AR-01 | Archive lists closed tabs, newest first, in groups: Today, yesterday and "N days ago" under 7 days, "N weeks ago" under 35, then month and year. | `BrowserMobileArchiveViewController.swift` 14-40 | `spaces/ArchiveScreen.kt` | apksim, gallery | done |
| AR-02 | A row shows the site icon (20 pt), the title and the address without http or https. A chat shows a bubble icon and "OpenArc Chat". | `BrowserMobileArchiveViewController.swift` 216-260 | `spaces/ArchiveScreen.kt` | apksim, gallery; a chat not seen | partial |
| AR-03 | Tapping a row restores the tab and closes the archive. | `BrowserMobileArchiveViewController.swift` 262-266, 559-569 | `spaces/ArchiveScreen.kt` | apksim, gallery | done |
| AR-04 | Swiping a row offers Delete. A full swipe does not delete. On Android a swipe past 0.35 of the row deletes; there is no button to press. | `BrowserMobileArchiveViewController.swift` 268-283 | `spaces/ArchiveScreen.kt` | apksim, gallery | done |
| AR-05 | Edit mode deletes rows one by one and shows Auto-Archive and Clear Archive in the toolbar. Android has no Edit mode: the ••• menu holds both, and a row is deleted by a swipe or its menu. | `BrowserMobileArchiveViewController.swift` 285-297, 369-384 | `spaces/ArchiveScreen.kt` | apksim, gallery | done |
| AR-06 | Search Archive looks 200 ms after typing stops, up to 256 characters, and waits while an input method composes. Android does not wait for composing, since its keyboards compose every word. | `BrowserMobileArchiveViewController.swift` 299-311, 408-412 | `spaces/ArchiveScreen.kt` | apksim, gallery; the length limit not tried | done |
| AR-07 | The list has pages of 50 with Newer and Older buttons; turning a page scrolls to the top. | `BrowserMobileArchiveViewController.swift` 414, 641-655 | `spaces/ArchiveScreen.kt` | apksim, gallery | done |
| AR-08 | Clear Archive asks "Clear Archive?". It removes everything archived up to that moment, search or not; tabs archived later stay. | `BrowserMobileArchiveViewController.swift` 588-639 | `spaces/ArchiveScreen.kt` | apksim, gallery; a tab archived after the question not tried | partial |
| AR-09 | Auto-Archive menu: Off, the default. | `BrowserMobileArchiveViewController.swift` 520-526 | `spaces/ArchiveScreen.kt` | apksim, gallery: the choice is kept; the archiving itself is AR-23 | done |
| AR-10 | Auto-Archive menu: After 12 Hours. | `BrowserMobileArchiveViewController.swift` 527-545 | `spaces/ArchiveScreen.kt` | apksim, gallery: the choice is kept; the archiving itself is AR-23 | done |
| AR-11 | Auto-Archive menu: After 1 Day. | `BrowserMobileArchiveViewController.swift` 527-545 | `spaces/ArchiveScreen.kt` | apksim, gallery: the choice is kept; the archiving itself is AR-23 | done |
| AR-12 | Auto-Archive menu: After 3 Days. | `BrowserMobileArchiveViewController.swift` 527-545 | `spaces/ArchiveScreen.kt` | apksim, gallery: the choice is kept; the archiving itself is AR-23 | done |
| AR-13 | Auto-Archive menu: After 7 Days. | `BrowserMobileArchiveViewController.swift` 527-545 | `spaces/ArchiveScreen.kt` | apksim, gallery: the choice is kept; the archiving itself is AR-23 | done |
| AR-14 | Auto-Archive menu: After 30 Days. | `BrowserMobileArchiveViewController.swift` 527-545 | `spaces/ArchiveScreen.kt` | apksim, gallery: the choice is kept; the archiving itself is AR-23 | done |
| AR-15 | Empty archive: "No Archived Tabs" with "Tabs you close appear here." | `BrowserMobileArchiveViewController.swift` 500-510 | `spaces/ArchiveScreen.kt` | apksim, gallery | done |
| AR-16 | A search with no result says "No Matching Tabs"; loading says "Loading Archive…". | `BrowserMobileArchiveViewController.swift` 500-510 | `spaces/ArchiveScreen.kt` | apksim, gallery: no match; loading is too quick to see | partial |
| AR-17 | While the archive changes, rows dim to 0.5 and cannot be tapped. | `BrowserMobileArchiveViewController.swift` 105-109, 257-258, 514-517 | `spaces/ArchiveScreen.kt` | — | partial |
| AR-18 | Escape ends the search first, then closes the archive. On Android the first Back closes the keyboard, the next one the archive. | `BrowserMobileArchiveViewController.swift` 66-68, 571-578 | `spaces/ArchiveScreen.kt` | apksim, gallery: Back closes the archive; with a keyboard up not seen | partial |
| AR-19 | The archive opens as its own sheet with Done, or pushed from Settings without it. | `BrowserMobileArchiveViewController.swift` 363-367 | `spaces/ArchiveScreen.kt` | apksim, gallery: as a sheet | partial |
| AR-20 | Closing a regular tab archives it with its title. A blank tab and a page that closed itself are not archived. | `BrowserMobileProfileDocument.swift` 616-642; `BrowserMobileWorkspace.swift` 1268-1276 | `ProfileDocument.kt` | unit test | done |
| AR-21 | Restoring opens the tab on this device with a new id and removes it from the archive. | `BrowserMobileProfileDocument.swift` 645-672 | `ProfileDocument.kt` | unit test | done |
| AR-22 | Deleting an archived chat deletes its messages when no tab uses it. | `BrowserMobileProfileDocument.swift` 807-848 | `ProfileDocument.kt` | unit test | done |
| AR-23 | Auto-Archive applies to Today tabs of the Spaces, not to this device's own tabs. A tab selected in any window is never archived. | `BrowserMobileProfileDocument.swift` 112-114, 249-294, 343-346 | `ProfileDocument.kt` | unit test | done |
| AR-24 | Signed out, the device checks for old tabs every 60 s while in front. Signed in, the sync service does it. | `BrowserMobileProfileDocument.swift` 125, 269-294, 787-805 | `ProfileDocument.kt` | — | partial |
| AR-25 | Auto-Archive waits until every open window has its tabs back. | `BrowserMobileProfileDocument.swift` 249-258; `BrowserMobileSceneSessions.swift` 85-90 | `ProfileDocument.kt`, `BrowserWorkspace.kt` | — | partial |

## Account and sync

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| AC-01 | Custom site searches sync through the account. | `BrowserMobileSiteSearch.swift` 6-84 | `sync/SiteSearchSync.kt` | unit test: a list that cannot be read never syncs; two test devices, local server | partial |
| AC-02 | Account & Sync screen signed out: logo, "Sync your Spaces" and "Sign in to keep your Spaces and tabs in step with OpenArc on your Mac." | `BrowserMobileAccountViewController.swift` 214-235, 506-519 | `spaces/AccountScreen.kt` | apksim, gallery with a made-up account | done |
| AC-03 | Sign in with Apple. iOS uses the system sheet and asks for name and email; Android uses the server's web sign-in for Apple. | `BrowserMobileAccountViewController.swift` 91-94, 672-676; `BrowserMobileAppleSignInService.swift` 145-154 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | Unit test of the callback; Apple itself not tried | partial |
| AC-04 | Continue with Google, in a system web sign-in window that returns to the app by its scheme. | `BrowserMobileAccountViewController.swift` 329-342; `BrowserMobileWebSignInService.swift` 76-92, 140-163 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | Unit test of start and callback | partial |
| AC-05 | Continue with GitHub, in the same web sign-in window. | `BrowserMobileAccountViewController.swift` 329-342; `BrowserMobileWebSignInService.swift` 76-92, 140-163 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | Local server with a stand-in for GitHub | partial |
| AC-06 | Google and GitHub show only when the server offers them. If the list did not load, Show Sign-In Options asks again. | `BrowserMobileAccountViewController.swift` 343-347, 533-547 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`, local server: only offered providers listed; screen: gallery with a made-up account, offered methods, also after signing out | partial |
| AC-07 | Sign In with Email opens an address field with Email Me a Code. The keyboard's Send does the same. | `BrowserMobileAccountViewController.swift` 350-380, 593-599 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`, local server: the code arrives by mail; screen: gallery with a made-up account, the address and the code step | partial |
| AC-08 | The code step says "Enter the 6-digit code sent to ADDRESS.", puts the cursor in a number field and lets the system fill in the code. | `BrowserMobileAccountViewController.swift` 375-389, 581-590 | `spaces/AccountScreen.kt` | apksim, gallery with a made-up account; filling in by the system not tried | partial |
| AC-09 | Send Again asks for a new code when the server's wait is over. | `BrowserMobileAccountViewController.swift` 390-395, 579 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest` without a wait | partial |
| AC-10 | Use a Different Email goes back to the address. | `BrowserMobileAccountViewController.swift` 396-400 | `account/AccountStore.kt` `cancelEmailSignIn`, `spaces/AccountScreen.kt` | — | partial |
| AC-11 | Cancel Sign-In shows while signing in. Closing the screen or sending the app to the background cancels too. | `BrowserMobileAccountViewController.swift` 264-266, 490, 164-169; `BrowserMobileSyncSession.swift` 289-292 | `account/AccountStore.kt` `cancelSignIn`; leaving the app keeps the sign-in, since the browser covers it, `spaces/AccountScreen.kt` | — | partial |
| AC-12 | After the first sign-in sync is off until Enable Sync, under "Sync shares your Spaces, folders, and tab addresses with your other devices through this server." | `BrowserMobileAccountViewController.swift` 247-254, 485-486, 525 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`, local server: nothing is pulled before Enable Sync; screen: gallery with a made-up account, the question and the text | partial |
| AC-13 | Pause Sync: "Sync is paused. Your data stays on this device." | `BrowserMobileAccountViewController.swift` 255, 487, 524 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`, also after a launch; screen: gallery with a made-up account, the button and the text | partial |
| AC-14 | Resume Sync. | `BrowserMobileAccountViewController.swift` 256-258, 488 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`; screen: gallery with a made-up account, the button | partial |
| AC-15 | Retry Sync shows after a sync error. It saves pending changes first, then pulls and pushes. | `BrowserMobileAccountViewController.swift` 259, 505; `BrowserMobileSyncSession.swift` 249-255 | `account/AccountStore.kt` `retrySync`, `spaces/AccountScreen.kt` | Automatic retry only: `AccountStoreTest` | partial |
| AC-16 | Sign Out keeps Spaces and tabs on the device. | `BrowserMobileAccountViewController.swift` 260-263; `BrowserMobileSyncSession.swift` 228-233 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`, local server: tokens gone, Spaces stay; screen: gallery with a made-up account, the button | partial |
| AC-17 | Signed in, the title is the account's email, else "Signed in". The status line names the sync state. | `BrowserMobileAccountViewController.swift` 506-530 | `spaces/AccountScreen.kt` | apksim, gallery with a made-up account | done |
| AC-18 | A profile tied to another account says "This profile belongs to another account." and does not sync. | `BrowserMobileAccountViewController.swift` 526 | `account/AccountStore.kt`, `SyncState.DIFFERENT_ACCOUNT`, `spaces/AccountScreen.kt` | screen: gallery with a made-up account, the text | partial |
| AC-19 | Delete Account… offers Delete Account, Delete Account and Website Data, and Cancel. | `BrowserMobileAccountViewController.swift` 624-644 | `spaces/AccountScreen.kt` | apksim, gallery with a made-up account | done |
| AC-20 | Deleting with website data also clears all cookies, caches and site storage of the browser. | `BrowserMobileSyncSession.swift` 124-129, 238-247 | `account/AccountStore.kt` `eraseWebsiteData` | — | partial |
| AC-21 | After deletion an alert says "Account deleted". Spaces and tabs on the device stay and no longer sync. | `BrowserMobileAccountViewController.swift` 661-670 | `account/AccountStore.kt`, `spaces/AccountScreen.kt` | `AccountStoreTest`, local server: account deleted, profile free for another; screen: gallery with a made-up account, the alert | partial |
| AC-22 | Sync runs only while a window is in front: it pushes 0.75 s after a change, pulls every 15 s and retries after 2 s. | `BrowserMobileSyncSession.swift` 63-64, 177-184 | `sync/SyncService.kt`, `sync/ProcessGlue.kt` | `AccountStoreTest` with short timings: rename both ways, offline, background; not yet run in the app | partial |
| AC-23 | While in front, sync checks tab expiry every 60 s and refreshes tab activity every 300 s. | `BrowserMobileSyncSession.swift` 65, 142-147 | `sync/SyncService.kt`, `ProfileDocument.kt` | — | partial |
| AC-24 | The device is registered by its name and platform (iOS or iPadOS). Android sends its own. | `BrowserMobileSyncSession.swift` 17-19 | `account/ServerClient.kt`: the device's name and "Android" | Local server takes it; the sender's model reaches the other device | done |
| AC-25 | The server address comes with the app and must be HTTPS without a path; HTTP only for localhost. Debug builds can change it in Account & Sync. | `BrowserMobileSyncSession.swift` 101-121, 131-164; `BrowserMobileAccountViewController.swift` 283-322, 610-619 | `account/AccountStore.kt` `setServer`, `spaces/AccountScreen.kt` | `AccountStoreTest` | partial |
| AC-26 | This device's own tabs also sync, as a list of open tabs under the device's model, 1 s after a change. Chats and private tabs are left out. | `BrowserMobileProfileDocument.swift` 126, 676-716, 766-777; `BrowserMobileWorkspace.swift` 985 | `ProfileDocument.kt`, `sync/SyncService.kt` | `AccountStoreTest`, local server: a tab reaches the other device | partial |
| AC-27 | The device's tab list has an id of its own, kept out of backups, so a restored phone does not write over the old one's list. | `BrowserMobileProfileDocument.swift` 6-34 | `ProfileDocument.kt` | — | partial |
| AC-28 | Closing a tab here removes it from the synced list at once. | `BrowserMobileProfileDocument.swift` 616-642, 726-764 | `ProfileDocument.kt` | — | partial |

## Blocking

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| BL-01 | After a blocking change in Site Settings the page reloads when the sheet closes. | `BrowserMobilePhoneViewController.swift` 1695-1698 | `SiteSettingsScreen.kt` | apksim | done |
| BL-02 | Block Ads switch, for all sites. | `BrowserMobilePrivacySettings.swift` 137-149; `BrowserMobileSiteSettingsViewController.swift` 26-36 | `PrivacyScreen.kt`, `Privacy.kt` | apksim | done |
| BL-03 | Block Cookie Banners switch, for all sites. | `BrowserMobilePrivacySettings.swift` 137-149; `BrowserMobileSiteSettingsViewController.swift` 26-36 | `PrivacyScreen.kt`, `Privacy.kt` | apksim gallery | partial |
| BL-04 | Block Trackers switch, for all sites. | `BrowserMobilePrivacySettings.swift` 137-149; `BrowserMobileSiteSettingsViewController.swift` 26-36 | `PrivacyScreen.kt`, `Privacy.kt` | apksim | done |
| BL-05 | Annoyances switch, off by default (AdGuard list). | `BrowserMobilePrivacySettings.swift` 150-151; `BrowserMobilePrivacy.swift` 7-31 | `PrivacyScreen.kt`, `Privacy.kt` | apksim gallery | partial |
| BL-06 | Pop-ups switch, on by default. | `BrowserMobilePrivacySettings.swift` 154-163; `BrowserMobilePrivacy.swift` 54, 70-73 | `PrivacyScreen.kt`, `Privacy.kt` | unit test | partial |
| BL-07 | HTTPS Only switch, on by default. | `BrowserMobilePrivacySettings.swift` 154-163; `BrowserMobilePrivacy.swift` 55, 70-73 | `PrivacyScreen.kt`, `Privacy.kt` | unit test | partial |
| BL-08 | More Block Lists page with a source under each name. | `BrowserMobilePrivacySettings.swift` 39, 104-136 | `PrivacyScreen.kt` | apksim gallery | done |
| BL-09 | Mobile Ads list (AdGuard), off by default. | `BrowserMobilePrivacy.swift` 14, 32 | `FilterLists.kt` | unit test | partial |
| BL-10 | Extra Tracking Protection list (uAssets), off by default. | `BrowserMobilePrivacy.swift` 15, 33 | `FilterLists.kt` | unit test | partial |
| BL-11 | App Banners list (AdGuard), off by default. | `BrowserMobilePrivacy.swift` 16, 34 | `FilterLists.kt` | unit test | partial |
| BL-12 | DNS Ad Blocking list (AdGuard), off by default. | `BrowserMobilePrivacy.swift` 17, 35 | `FilterLists.kt` | unit test | partial |
| BL-13 | Malware list (uAssets), off by default. | `BrowserMobilePrivacy.swift` 18, 37 | `FilterLists.kt` | unit test | partial |
| BL-14 | Scam and Fake Sites list (HaGeZi), off by default. | `BrowserMobilePrivacy.swift` 19, 38 | `FilterLists.kt` | unit test | partial |
| BL-15 | Gambling list (Steven Black), off by default. | `BrowserMobilePrivacy.swift` 20, 39 | `FilterLists.kt` | unit test | partial |
| BL-16 | uBlock Origin list (uAssets), off by default. | `BrowserMobilePrivacy.swift` 21, 36 | `FilterLists.kt` | unit test | partial |
| BL-17 | Enable All turns every list of More Block Lists on. | `BrowserMobilePrivacySettings.swift` 55-70 | `PrivacyScreen.kt` | — | partial |
| BL-18 | An extra list downloads when it is turned on, shows "Updating filter lists…", and is renewed after 24 hours. Turning it off drops it at once. | `BrowserMobilePrivacy.swift` 136-146, 153-187 | `ListFiles.kt`, `Privacy.kt` | unit test | done |
| BL-19 | Lists over 40000 lines are cut into parts, each with all the exceptions. The Android engine may need no such split. | `BrowserMobilePrivacy.swift` 92-110 | `FilterLists.kt` | — | partial |
| BL-20 | Extra lists follow the site's exceptions: Extra Tracking Protection goes with trackers, the rest with ads. | `BrowserMobilePrivacy.swift` 114-123 | `Privacy.kt` | unit test | done |
| BL-21 | Update Filter Lists downloads the lists again now; off while updating or when nothing is on. The footer reads "Updating filter lists…" or "Filter lists updated 2 days ago." | `BrowserMobilePrivacySettings.swift` 24-32, 87-95, 164-168, 195-201 | `PrivacyScreen.kt`, `ListFiles.kt` | apksim | done |
| BL-22 | Sites with Exceptions: each site with what is allowed ("Ads allowed", "Cookie banners allowed", "Trackers allowed") or "Nothing blocked". Swipe Block removes the exception. The section is absent when empty. | `BrowserMobilePrivacySettings.swift` 77-85, 169-177, 209-266 | `PrivacyScreen.kt` | apksim gallery | partial |
| BL-23 | Site Settings: Block Ads for this site. Off and locked while it is off for all sites. | `BrowserMobileSiteSettingsViewController.swift` 105-118, 138-144 | `SiteSettingsScreen.kt` | apksim | done |
| BL-24 | Site Settings: Block Cookie Banners for this site. | `BrowserMobileSiteSettingsViewController.swift` 105-118, 138-144 | `SiteSettingsScreen.kt` | — | partial |
| BL-25 | Site Settings: Block Trackers for this site. | `BrowserMobileSiteSettingsViewController.swift` 105-118, 138-144 | `SiteSettingsScreen.kt` | apksim | done |
| BL-26 | Ads use EasyList, plus RU AdList when a preferred language belongs to the Russian-speaking region. | `BrowserContentBlocking.swift` 16-53 | `FilterLists.kt` | unit test | done |
| BL-27 | Trackers use EasyPrivacy. | `BrowserContentBlocking.swift` 54-59 | `FilterLists.kt` | apksim | done |
| BL-28 | Cookie banners use EasyList Cookie List. | `BrowserContentBlocking.swift` 60-65 | `FilterLists.kt` | unit test | partial |
| BL-29 | Ads, trackers and cookie banners are blocked by default. | `BrowserContentBlocking.swift` 92-94 | `Privacy.kt` | apksim | done |
| BL-30 | Copies of the lists come with the app and work until the first download. | `BrowserContentBlocking.swift` 72-73 | `ListFiles.kt` | unit test | done |
| BL-31 | A site's exception is kept per kind of blocking, by host without "www.", and covers its subdomains. | `BrowserContentBlocking.swift` 95-98, 134-138 | `Privacy.kt` | unit test | done |
| BL-32 | The main lists update every 4 days, checked hourly. | `BrowserFilterListUpdater.swift` 35, 112 | `ListFiles.kt` | unit test | done |
| BL-33 | Element hiding uses a style sheet the page cannot see. A frame gets only the rules for its own site. | `BrowserContentBlocking.swift` 240-245, 275-279 | `BlockerRules.kt` | — | partial |

## Extensions

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| EX-01 | Extensions run on iOS 18.4 and later through the engine's WebExtensions support. Android needs the same support in its Chromium build, which upstream turns off for phones. | `BrowserMobileExtensions.swift` 14-61 | — | — | todo |
| EX-02 | Install: on an extension's page in the Chrome Web Store or addons.mozilla.org a floating Add to OpenArc button shows 16 pt above the bar. It hides once the extension is installed. | `BrowserWebKitEngine.swift` 1571-1606; `BrowserMobileExtensions.swift` 122-128 | `ui/extensions/WindowExtensions.kt` | apksim, made-up extensions; Chrome Web Store only | done |
| EX-03 | "Downloading Extension…" shows while the package loads, with Cancel. | `BrowserMobileExtensions.swift` 131-164 | `ui/extensions/ExtensionInstaller.kt` | apksim, made-up extensions; behind Chromium's own dialog not seen | partial |
| EX-04 | Add Extension sheet: icon, name, store, version, what it can do under "It Can", and Cancel and Add. Swiping it away means no. | `BrowserMobileExtensionInstallViewController.swift` 31-150, 219-227 | `ui/extensions/ExtensionInstaller.kt` | apksim, made-up extensions; the engine gives no version, and Chromium asks with its own dialog instead | partial |
| EX-05 | Features the engine lacks are listed under "Not Supported Here" before installing and in the extension's page. | `BrowserMobileExtensionInstallViewController.swift` 84-133; `BrowserMobileExtensionsViewController.swift` 391-399 | — | — | n/a: not on Android, Chromium takes no Firefox add-ons; for the owner to strike |
| EX-06 | Firefox add-ons install as "Partially compatible". Chromium cannot take them unless they are Chrome-compatible. | `BrowserMobileExtensionInstallViewController.swift` 173-186; `BrowserMobileExtensionsViewController.swift` 86-89 | — | — | n/a: not on Android, Chromium takes no Firefox add-ons; for the owner to strike |
| EX-07 | Extensions settings: installed ones with icon, store, version and state (Off, Failed to load, Partially compatible). | `BrowserMobileExtensionsViewController.swift` 71-101 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions; no store in the row, the engine does not tell it | partial |
| EX-08 | Extensions settings: Chrome Web Store opens the store in a new tab. | `BrowserMobileExtensionsViewController.swift` 102-110, 133-139 | `ui/extensions/ExtensionsScreen.kt` | apksim | done |
| EX-09 | Extensions settings: Firefox Add-ons opens addons.mozilla.org in a new tab. | `BrowserMobileExtensionsViewController.swift` 102-110, 133-139 | — | — | n/a: not on Android, Chromium takes no Firefox add-ons; for the owner to strike |
| EX-10 | Check for Updates looks now and says "Extensions Are Up to Date" or "Updated N Extensions". | `BrowserMobileExtensionsViewController.swift` 111-119, 155-172 | `ui/extensions/ExtensionsScreen.kt`, `ui/extensions/ExtensionInstaller.kt` | apksim, made-up extensions | done |
| EX-11 | Extensions update by themselves about once a day when the app opens. | `BrowserMobileExtensions.swift` 82-89; `BrowserMobileExtensionsViewController.swift` 64-65 | `ui/extensions/WindowExtensions.kt`, `ui/extensions/ExtensionInstaller.kt` | apksim, made-up extensions: the check at launch; the next day's not seen | partial |
| EX-12 | Extension page: Enabled switch. | `BrowserMobileExtensionsViewController.swift` 219-223, 251-255 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions | done |
| EX-13 | Extension page: source, version and the load error in red. | `BrowserMobileExtensionsViewController.swift` 256-271 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions: version; the red error not seen, no source from the engine | partial |
| EX-14 | Extension page, Site Access: All Requested Sites. | `BrowserMobileExtensionsViewController.swift` 272-276, 319-320 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions | done |
| EX-15 | Extension page, Site Access: Only Selected Sites, starting empty. | `BrowserMobileExtensionsViewController.swift` 277-281, 321-323 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions | done |
| EX-16 | Selected sites: Add Site… takes a host or address and covers its subdomains; swipe to Remove. | `BrowserMobileExtensionsViewController.swift` 282-290, 335-357, 404-424 | `ui/extensions/ExtensionsScreen.kt`, `ui/extensions/ExtensionParts.kt` | apksim, made-up extensions; unit test | done |
| EX-17 | Extension page: Allow in Private Browsing switch, off by default. On iOS it changes nothing for private tabs, which run no extensions at all. | `BrowserMobileExtensionsViewController.swift` 224-228, 291-295 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions: the switch; Chromium honors it in private tabs | done |
| EX-18 | Extension page: Extension Options opens the extension's own page in a sheet, shown only when it has one. | `BrowserMobileExtensionsViewController.swift` 296-300, 388-390; `BrowserMobileExtensions.swift` 189-196 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions: opens in a tab; a sheet needs a second page view from the engine | partial |
| EX-19 | Extension page: Remove Extension asks first and deletes its settings and data. | `BrowserMobileExtensionsViewController.swift` 306-310, 426-445 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions | done |
| EX-20 | Extensions from the page menu lists the actions for the page with icon, title and a red badge. A disabled action is gray. | `BrowserMobileExtensionActionsViewController.swift` 48-119 | `ui/extensions/ExtensionActions.kt` | apksim, made-up extensions | done |
| EX-21 | With no extensions the list says "No Extensions" and how to add one. Manage Extensions opens the settings. | `BrowserMobileExtensionActionsViewController.swift` 52-72, 104-108 | `ui/extensions/ExtensionActions.kt` | apksim | done |
| EX-22 | An action's popup opens as a sheet of half or full height, or a popover 360 by 520 pt in a wide window. | `BrowserMobileExtensions.swift` 336-360 | `ui/extensions/ExtensionActions.kt`, `ui/extensions/Popover.kt` | apksim, made-up extensions: sheet and popover, a popup that grows and closes | done |
| EX-23 | The actions list is a sheet, or a popover 340 by 380 pt in a wide window. | `BrowserMobileExtensionActionsViewController.swift` 122-139 | `ui/extensions/ExtensionActions.kt`, `ui/extensions/Popover.kt` | apksim, made-up extensions | done |
| EX-24 | An extension asking for more permissions or sites shows "Allow “NAME” to:" with Don’t Allow and Allow. The answer is remembered. | `BrowserMobileExtensions.swift` 275-328, 377-392 | — | —; Chromium's own dialog asks | partial |
| EX-25 | An extension can open tabs, in front or in the background, and close, reload, zoom and move the pages it sees. A new window becomes tabs of the current one. | `BrowserMobileExtensions.swift` 215-259; `BrowserWebKitExtensionTabs.swift` 55-165 | — | — | todo |
| EX-26 | An extension's own page opens in a sheet, not a tab. | `BrowserMobileExtensions.swift` 230-240; `BrowserMobileExtensionInstallViewController.swift` 232-258 | — | —; opens in a tab, as EX-18 | partial |
| EX-27 | Extensions cannot talk to native apps: "OpenArc has no native app for this extension." | `BrowserMobileExtensions.swift` 362-375 | — | — | todo |
| EX-28 | A package installs only from the store's own hosts and with a valid signature (Chrome) or matching checksum (Firefox); otherwise it is refused with the reason. | `BrowserWebExtensionPackage.swift` 9-34; `BrowserWebExtensionStore.swift` 96-105 | — | — | todo |
| EX-29 | An update check is due 23 hours after the last one. An update keeps the extension's data, site access and on or off state. | `BrowserWebExtensionStore.swift` 168-172; `BrowserWebExtensionLibrary.swift` 412-460 | `ui/extensions/ExtensionInstaller.kt` | —; the core's 23 hours, the engine keeps the data | partial |
| EX-30 | An extension that fails to load stays off with its error, and the others still load. | `BrowserWebExtensionLibrary.swift` 228-235 | `ui/extensions/ExtensionsScreen.kt` | apksim, made-up extensions: "Failed to load" beside working ones; no real broken one | partial |

## Downloads and files

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| DL-01 | Before a download is written, an alert asks "Download NAME?" with "from host", Cancel and Download. It appears over any sheet. Cancel drops the transfer. | `BrowserMobilePhoneViewController.swift` 3506-3534 | `ui/shell/WindowDownloads.kt` | apksim | partial |
| DL-02 | A confirmed download shows a toast 20 pt above the bar, at most 362 pt wide; the first rises 0.1 s later on a 0.16 s spring, later ones stack newest first. | `BrowserMobilePhoneViewController.swift` 812-818, 3467-3504 | — | — | todo |
| DL-03 | Tapping a toast removes it and opens Downloads. | `BrowserMobilePhoneViewController.swift` 3536-3540 | — | — | todo |
| DL-04 | The toast's cross cancels a running transfer. The last toast shows the cancelled state and drops under the bar in 0.06 s; with others left it goes at once. | `BrowserMobilePhoneViewController.swift` 3542-3571 | — | — | todo |
| DL-05 | Toasts hide (0.1 s) while a panel, search or the switcher is up and come back in 0.2 s. They ride the bar as it collapses. | `BrowserMobilePhoneViewController.swift` 110-115 | — | — | todo |
| DL-06 | A download toast is a violet pill 51 pt high with 16 pt corners. | `BrowserMobileDownloadToasts.swift` 14-15 | — | — | todo |
| DL-07 | Toast state while running: "1.3 MB of 3 MB", or the bytes alone when the size is unknown. | `BrowserMobileDownloadToasts.swift` 72-90 | — | — | todo |
| DL-08 | Toast state when done: "Tap to open download". | `BrowserMobileDownloadToasts.swift` 72-90 | — | — | todo |
| DL-09 | Toast state when stopped: "Download Cancelled", or the error's text. | `BrowserMobileDownloadToasts.swift` 72-90 | — | — | todo |
| DL-10 | Toasts stay until closed or tapped. | `BrowserMobileDownloadToasts.swift` 7-10 | — | — | todo |
| DL-11 | The Downloads screen opens as its own sheet with Done, or pushed from Settings without it. | `BrowserMobileDownloadsViewController.swift` 591-603 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers: as a sheet | partial |
| DL-12 | A row shows a file icon by type: archive orange, PDF red, image teal, video indigo, audio pink, other blue. Audio is purple on Android. | `BrowserMobileDownloadsViewController.swift` 833-848 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers | done |
| DL-13 | A running row shows "Downloading · 1.3 MB of 3 MB", a progress bar when the size is known, and a cross that cancels. Android shows the amount alone and also has Pause and Resume. | `BrowserMobileDownloadsViewController.swift` 792-818 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers | done |
| DL-14 | A finished row shows its size and the host it came from. | `BrowserMobileDownloadsViewController.swift` 818-823 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers | done |
| DL-15 | Tapping a finished row or its button opens Save to Files, which puts a copy where the person chooses. On Android a finished file already is in the public Downloads folder, so there is no picker: a tap opens it, and its menu shares it. | `BrowserMobileDownloadsViewController.swift` 192-197, 503-546, 649-708 | `spaces/DownloadsScreen.kt`, `downloads/PublicFolder.kt` | unit test; saving through the media store not run: apksim has none | partial |
| DL-16 | While the copy is prepared the row says "Preparing File…" and the other rows wait. | `BrowserMobileDownloadsViewController.swift` 809, 819, 507-510 | — | — | n/a: nothing to prepare, see DL-15 |
| DL-17 | Other row states: "Saving…", "Cancelled", "Deleting…" and "Failed" in red with the reason. | `BrowserMobileDownloadsViewController.swift` 810-830 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers: Cancelled and Failed; Saving… is too quick to see | partial |
| DL-18 | Swiping a row offers Delete. A full swipe does not delete. On Android the swipe itself asks. | `BrowserMobileDownloadsViewController.swift` 199-215 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers | done |
| DL-19 | Long press on a row offers Delete, disabled while the file is in use. Android also has Open, Share and Remove from List. | `BrowserMobileDownloadsViewController.swift` 217-236 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers | done |
| DL-20 | Delete asks "Delete Download?" and says copies saved to Files stay. Android deletes the file in the public folder. | `BrowserMobileDownloadsViewController.swift` 422-447 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers, unit test | done |
| DL-21 | The trash button asks "Clear Completed Downloads?" with the count. It removes only those finished when it was pressed. Android keeps the files and says no count. | `BrowserMobileDownloadsViewController.swift` 449-477; `BrowserMobileDownloads.swift` 173-204 | `spaces/DownloadsScreen.kt`, `downloads/Downloads.kt` | apksim, gallery with made-up transfers, unit test | done |
| DL-22 | Empty screen: "No Downloads" with "Files you download appear here." Loading says "Loading Downloads…". | `BrowserMobileDownloadsViewController.swift` 374-385 | `spaces/DownloadsScreen.kt` | apksim, gallery with made-up transfers; the list is never loading | done |
| DL-23 | Escape closes the screen. Back does it on Android. | `BrowserMobileDownloadsViewController.swift` 39-41 | `spaces/DownloadsScreen.kt` | — | partial |
| DL-24 | Leaving the app closes an open delete question and stops preparing a copy. On Android the question stays. | `BrowserMobileDownloadsViewController.swift` 562-577 | `spaces/DownloadsScreen.kt` | — | partial |
| DL-25 | Progress updates every 250 ms. | `BrowserMobileDownloads.swift` 520-548 | `spaces/DownloadsScreen.kt`, `downloads/Downloads.kt` | apksim, gallery with made-up transfers: progress moves; its pace is the engine's | partial |
| DL-26 | Each download has its own folder named by a UUID, so equal names do not collide. File names are cleaned and cut to 200 bytes. On Android the public folder gives equal names a number. | `BrowserMobileDownloadDisk.swift` 68-107 | `downloads/Downloads.kt`, `downloads/PublicFolder.kt` | — | partial |
| DL-27 | Only finished downloads survive a restart. Folders of unfinished ones are removed at the next load; there is no resume. | `BrowserMobileDownloadDisk.swift` 191-224; `BrowserMobileDownloads.swift` 408-419 | `downloads/Downloads.kt` | unit test; apksim, gallery with made-up transfers | done |
| DL-28 | The source address is stored cleaned by the core. | `BrowserMobileDownloads.swift` 190-193, 315-328 | `downloads/Downloads.kt` | unit test | done |
| DL-29 | A finished file is used only if it is a plain file in its own folder, never a link out of it. | `BrowserMobileDownloadDisk.swift` 241-257 | `downloads/Downloads.kt` | — | n/a: the file is an address of the media store, not a path |
| DL-30 | A file missing on disk shows as failed: "The downloaded file is no longer available." | `BrowserMobileDownloadDisk.swift` 76-92 | `downloads/Downloads.kt` | unit test | done |

## Media

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| ME-01 | A site's own player may fill the screen only in a wide window, unless Always Use System Player is on. | `BrowserMobilePhoneViewController.swift` 719-725 | — | — | todo |
| ME-02 | Videos play inline, without going full screen by themselves. | `BrowserWebKitEngine.swift` 1320 | — | — | todo |
| ME-03 | After a site's full screen ends the page returns to its place under the bar. | `BrowserWebKitEngine.swift` 1148-1153, 1378-1385 | — | — | todo |
| ME-04 | The app sets no background audio mode, so it asks the system for no playback after it leaves the screen. Android should decide on a media notification for playing pages. | `OpenArciOS-Info.plist` 75-111 | — | — | todo |
| ME-05 | Autoplay and picture in picture follow the engine's defaults; the app changes neither. | `BrowserWebKitEngine.swift` 1316-1322 | — | — | todo |

## Dialogs and authentication

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| DI-01 | JavaScript alert: titled with the site's origin, OK. | `BrowserMobileJavaScriptDialogPresenter.swift` 47-104 | `ui/shell/Prompts.kt` | apksim | done |
| DI-02 | JavaScript confirm: Cancel and OK. | `BrowserMobileJavaScriptDialogPresenter.swift` 79-91 | `ui/shell/Prompts.kt` | apksim | done |
| DI-03 | JavaScript prompt: a text field with the page's default text, no autocorrect, Cancel and OK. | `BrowserMobileJavaScriptDialogPresenter.swift` 70-83 | `ui/shell/Prompts.kt` | apksim | done |
| DI-04 | A page dialog that cannot show (hidden window, another sheet open) is answered Cancel at once, so the page never hangs. | `BrowserMobileJavaScriptDialogPresenter.swift` 57-65 | `ui/shell/Prompts.kt` | — | partial |
| DI-05 | Changing the tab or the page closes its dialog. | `BrowserMobileJavaScriptDialogPresenter.swift` 31-56, 106-137 | `ui/shell/Prompts.kt` | — | partial |
| DI-06 | HTTP sign-in: the origin as title, "Authentication required", the realm (control and direction characters removed, 200 characters at most), Username, Password, Cancel, Sign In. | `BrowserMobileHTTPAuthenticationPresenter.swift` 77-170 | `ui/shell/Prompts.kt` | apksim | done |
| DI-07 | After a wrong HTTP password: "The username or password was not accepted. Try again." | `BrowserMobileHTTPAuthenticationPresenter.swift` 120-122 | `ui/shell/Prompts.kt` | — | partial |
| DI-08 | HTTP sign-in fields offer saved passwords and turn off autocorrect and smart quotes. They are emptied when the dialog closes. | `BrowserMobileHTTPAuthenticationPresenter.swift` 129-149, 178 | `ui/shell/Prompts.kt` | — | partial |
| DI-09 | The HTTP password goes to the server only if the same window still shows the same page. | `BrowserMobileHTTPAuthenticationPresenter.swift` 187-193 | — | — | todo |
| DI-10 | HTTP sign-in works for Basic only, not for proxies, and is not saved between launches. | `BrowserWebKitEngine.swift` 371-388, 1242 | — | — | todo |
| DI-11 | Page dialogs come one at a time and only from the page in front, once it has drawn. | `BrowserWebKitEngine.swift` 848-868 | `ui/shell/Prompts.kt` | — | partial |
| DI-12 | A page's file field offers the photo library, the camera and files, one or many. It is the engine's own sheet; Android uses the system pickers and a camera intent. | `BrowserWebKitEngine.swift` 1997-2144; `OpenArciOS-Info.plist` 78-79 | `WebViewPageEngine.kt` | apksim: the picker intent; it has no picker | partial |

## Permissions

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| PE-01 | A page asking for the camera gets the engine's own question per site. The app has the system permission text for it. Android must show its own site prompt and then the system one. | `OpenArciOS-Info.plist` 78-79 | `ui/shell/Prompts.kt` | apksim: it has no camera to ask for | partial |
| PE-02 | A page asking for the microphone gets the engine's own question per site. | `OpenArciOS-Info.plist` 82-83 | `ui/shell/Prompts.kt` | apksim: it has no camera to ask for | partial |
| PE-03 | A page asking for the location gets the engine's own question per site; only while the app is in use. | `OpenArciOS-Info.plist` 80-81 | `ui/shell/Prompts.kt` | apksim: allowed, and asked again after Back | done |
| PE-04 | Saving an image to photos asks for add-only access. Android needs no permission through MediaStore. | `OpenArciOS-Info.plist` 86-87 | — | — | todo |
| PE-05 | Dictation asks for the microphone and speech recognition. | `OpenArciOS-Info.plist` 82-85 | `ui/ai/Microphone.kt` (Android has one permission for both) | apksim, gallery: asked, allowed and denied | partial |
| PE-06 | iOS keeps no list of site permissions in Site Settings. Android's engine stores them, so it needs a place to reset them. | `BrowserMobileSiteSettingsViewController.swift` 20-150 | `SiteSettingsScreen.kt` | apksim gallery | done |
| PE-07 | Pages under Screen Time limits are covered by the system's screen (iOS 26). | `BrowserWebKitEngine.swift` 1342 | — | — | todo |

## AI: summary, chat, voice and dictation

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| AI-01 | Voice assistant: opens on holding New Tab, knows the page's title, address and text, and answers aloud. If it hands over a search, the question opens as a web search in a new tab. | `BrowserMobilePhoneViewController.swift` 3196-3243 | `ui/ai/VoiceAssistantView.kt`, `ui/shell/BrowserWindow.kt` | apksim, gallery with a scripted voice; in the app the hold, where apksim has no recognizer | partial |
| AI-02 | The voice assistant ends when the app goes to the background. | `BrowserMobilePhoneViewController.swift` 3450-3454 | `ui/ai/VoiceAssistantView.kt` | — | partial |
| AI-03 | A chat is a tab: its picture, title and state are kept while the tab is open, and closing the tab ends it. Links in a chat open in a new tab. | `BrowserMobilePhoneViewController.swift` 2375-2406 | `ui/ai/ChatView.kt`, `ui/shell/BrowserWindow.kt` | apksim, gallery with a scripted model: the tab and links; closing it not seen | partial |
| AI-04 | Voice assistant screen: the page dims (white 0.115 at 0.75) under a violet, blue and red glow from the bottom half. It comes in on a 0.3 s spring and goes in 0.2 s. | `BrowserMobileVoiceAssistantView.swift` 37-61, 118-148, 176-248 | `ui/ai/VoiceAssistantView.kt` | apksim, gallery | done |
| AI-05 | It greets "Hi! How can I help?" and then shows what it hears and its answer, 23 pt, 121 pt above the bottom and growing up. | `BrowserMobileVoiceAssistantView.swift` 14, 43-48, 65-78, 101-104 | `ui/ai/VoiceAssistantView.kt` | apksim, gallery | done |
| AI-06 | A capsule of 11 bars (181 by 39 pt) moves with the voice while listening, runs as a wave while thinking and pulses while speaking. | `BrowserMobileVoiceAssistantView.swift` 15-21, 82-116, 159-169 | `ui/ai/VoiceAssistantView.kt` | apksim, gallery | done |
| AI-07 | A tap anywhere ends the assistant. | `BrowserMobileVoiceAssistantView.swift` 60, 150-152 | `ui/ai/VoiceAssistantView.kt` | apksim, gallery | done |
| AI-08 | It takes the question after 1.2 s of silence. Silence from the start ends it. | `BrowserMobileVoiceAssistant.swift` 30, 143-164 | `data/ai/VoiceAssistant.kt`, `ui/ai/VoiceAssistantView.kt` | unit test; apksim, gallery with a scripted voice | partial |
| AI-09 | It answers with the on-device model (Apple Intelligence, iOS 26) in one to three short sentences in the person's language. Android: Gemini Nano through ML Kit GenAI. | `BrowserMobileVoiceAssistant.swift` 35-38, 81-95, 165-182 | `data/ai/VoiceAssistant.kt`, `device-ai/GeminiNano.kt` | apksim, gallery with a scripted model | partial |
| AI-10 | The model gets the page's title, address and the first 6000 characters of its text. | `BrowserMobileVoiceAssistant.swift` 32, 81-95 | `data/ai/VoiceAssistant.kt` | unit test | partial |
| AI-11 | With no on-device model the question goes to search. Android asks the chat provider first when it is set up, without the page; a private tab goes to search. | `BrowserMobileVoiceAssistant.swift` 165-168 | `data/ai/VoiceAssistant.kt` | unit test | done |
| AI-12 | The answer is read aloud in the voice search language while other sound gets quieter. Then it listens again and remembers the talk. | `BrowserMobileVoiceAssistant.swift` 169-197, 200-210 | `data/ai/VoiceAssistant.kt` | unit test; no real voice yet | partial |
| AI-13 | When the model fails it says "Sorry, I can’t answer that." | `BrowserMobileVoiceAssistant.swift` 172-178 | `data/ai/VoiceAssistant.kt`, `ui/ai/VoiceAssistantView.kt` | unit test | partial |
| AI-14 | Dictation uses the system recognizer, on the device when the language allows, with text shown as it is heard. Android: `SpeechRecognizer`, on-device when available. | `BrowserMobileDictation.swift` 241-286 | `data/ai/Dictation.kt`, `ui/ai/DictationButton.kt` | apksim, gallery with a scripted voice; no real recognizer yet | partial |
| AI-15 | With an OpenAI key set, dictation records and sends the sound to Whisper; text comes at the end. | `BrowserMobileDictation.swift` 111-131, 136-171, 198-239 | `data/ai/Dictation.kt`, `data/ai/Whisper.kt` | unit test | partial |
| AI-16 | Whisper recording stops after 1.3 s of quiet, after 8 s with no speech, or at 60 s. | `BrowserMobileDictation.swift` 301-337 | `data/ai/Dictation.kt` | unit test | partial |
| AI-17 | Dictation quiets other sound while it listens and gives the sound back after. | `BrowserMobileDictation.swift` 206-207, 253-257, 288-294 | `data/ai/Dictation.kt` | — | partial |
| AI-18 | The microphone level drives the bars and rings, from -50 dB to 0. | `BrowserMobileDictation.swift` 54-63 | `data/ai/Dictation.kt`, `ui/ai/VoiceAssistantView.kt`, `ui/ai/DictationButton.kt` | unit test; apksim, gallery | partial |
| AI-19 | Summary screen: the page shrinks into a small picture at the left (29 percent of the width, at most 146 pt, 20 pt corners) beside its title and host, over a dark blur. 0.43 s in, 0.32 s out. | `BrowserMobileSummaryViewController.swift` 248-305, 378-386; `BrowserMobileAnswerViewController.swift` 60-99 | `ui/ai/SummaryScreen.kt`, `ui/ai/AnswerOverlay.kt` | apksim, the app and the gallery | done |
| AI-20 | The summary is a short lead paragraph and up to three points with headings, in the page's language. Text appears as it is written, redrawn every 0.1 s. | `BrowserMobileSummaries.swift` 33-38; `BrowserMobileSummaryViewController.swift` 307-327, 353-363, 418-431 | `data/ai/PageSummaries.kt`, `ui/ai/SummaryScreen.kt` | unit test; apksim, gallery with a scripted model | partial |
| AI-21 | Summaries come from the on-device model (first 5000 characters) or from ChatGPT (32000). Android: Gemini Nano through ML Kit GenAI in place of Apple Intelligence. | `BrowserMobileSummaries.swift` 147-160 | `data/ai/PageSummaries.kt`, `device-ai/GeminiNano.kt` | unit test | partial |
| AI-22 | The last 24 summaries stay in memory and show at once for the same page, text and provider. Private ones are not kept. | `BrowserMobileSummaries.swift` 40-44, 94-106; `BrowserMobileSummaryViewController.swift` 341-346, 367 | `data/ai/PageSummaries.kt` | unit test | done |
| AI-23 | A private tab's summary always uses the on-device model. | `BrowserMobileSummaryViewController.swift` 336, 347-352 | `data/ai/PageSummaries.kt` | unit test | done |
| AI-24 | The summary's footer names the provider and opens Page Summaries; coming back summarizes again. | `BrowserMobileSummaryViewController.swift` 235-242, 388-410 | `ui/ai/SummaryScreen.kt` | apksim, gallery | done |
| AI-25 | Closing the summary stops it and grows the picture back into the page. | `BrowserMobileSummaryViewController.swift` 295-305 | `ui/ai/SummaryScreen.kt`, `ui/ai/AnswerOverlay.kt` | apksim, gallery | done |
| AI-26 | Page Summaries setting: Apple Intelligence, the default, with "Unavailable on this device" where it cannot run. | `BrowserMobileSummaryViewController.swift` 82-89, 98; `BrowserMobileSummaries.swift` 60-65 | `ui/ai/AiProvidersScreen.kt` | apksim, the app and the gallery | done |
| AI-27 | Page Summaries setting: ChatGPT. Without a sign-in it starts one and is chosen after. | `BrowserMobileSummaryViewController.swift` 82-98, 160 | `ui/ai/AiProvidersScreen.kt`, `ui/ai/AiSetup.kt` | apksim, gallery: the choice; no sign-in was made | partial |
| AI-28 | ChatGPT sign-in opens OpenAI's page in an in-app browser and returns through a local server at 127.0.0.1:1455 (`/auth/callback`). | `BrowserMobileSummaryViewController.swift` 135-167; `BrowserChatGPTSignIn.swift` 58-71, 237-291 | `data/ai/ChatGptAccount.kt`, `ui/ai/AiSetup.kt` | unit test; no sign-in was made | partial |
| AI-29 | The ChatGPT account screen shows the state, Sign In with ChatGPT, Use Another Account and Sign Out of ChatGPT. | `BrowserMobileSummaryViewController.swift` 52-81, 107-115 | `ui/ai/AiProvidersScreen.kt` | apksim, gallery: signed out only | partial |
| AI-30 | Closing the ChatGPT sign-in page cancels it. | `BrowserMobileSummaryViewController.swift` 117 | `data/ai/ChatGptAccount.kt`, `ui/ai/AiSetup.kt` | unit test | partial |
| AI-31 | The ChatGPT app registration is shared to the person's other devices through iCloud Keychain. Android has no such sync; each device registers. | `BrowserMobileSummaries.swift` 51-74, 108-114 | `data/ai/ChatGptAccount.kt`, `data/ai/SecretStore.kt` | unit test | partial |
| AI-32 | Signing out of ChatGPT deletes the tokens and the kept summaries and brings back the on-device choice. | `BrowserMobileSummaries.swift` 116-123 | `data/ai/AiServices.kt`, `ui/ai/AiProvidersScreen.kt` | — | partial |
| AI-33 | ChatGPT tokens renew by themselves, 180 s before they end or after a 401. | `BrowserMobileSummaries.swift` 181-189, 251-259; `BrowserChatGPTSignIn.swift` 71, 150 | `data/ai/ChatGptAccount.kt` | unit test | done |
| AI-34 | The app picks the lightest GPT model the account has, tries up to three and keeps the one that worked for 30 minutes. | `BrowserMobileSummaries.swift` 162-179, 191-202, 211-249 | `data/ai/ChatGpt.kt` | unit test | done |
| AI-35 | Nothing is stored at OpenAI by request (`store` is false). | `BrowserMobileSummaries.swift` 24-30 | `data/ai/ChatGpt.kt` | unit test | done |
| AI-36 | Chat opens as a tab `openarc://chat/<id>` on a dark screen: the talk above and a glass field at the bottom, at most 656 pt wide. | `BrowserMobileChatViewController.swift` 77-150; `BrowserMobileChatThread.swift` 23-29 | `ui/ai/ChatView.kt`, `ui/ai/ChatComposer.kt` | apksim, gallery, also a tablet and landscape | done |
| AI-37 | A chat asked from search sends its first question at once. | `BrowserMobileChatViewController.swift` 128 | `ui/ai/ChatView.kt`, `ui/ai/AiSetup.kt`, `ui/shell/BrowserWindow.kt` | apksim, gallery with a scripted model; in the app up to the choice of a model | done |
| AI-38 | Chat answers stream as Markdown: headings, lists, quotes, tables, links, code. | `BrowserMobileChatMarkup.swift` 8-64; `BrowserMobileChatViewController.swift` 215-267 | `data/ai/ChatMarkup.kt`, `ui/ai/ChatRows.kt`, `ui/ai/ChatCells.kt` | unit test; apksim, gallery with a scripted model, also right to left | done |
| AI-39 | Code blocks show the language and a Copy button; the button shows a check mark for 1.4 s. | `BrowserMobileChat.js` 40-100 | `ui/ai/ChatCells.kt` | apksim, gallery | done |
| AI-40 | An HTML block has a Code and Preview switch. The preview is cleaned: no scripts, a fixed list of tags and styles, http links only. | `BrowserMobileChat.js` 1-35, 75-100 | `ui/ai/HtmlPreview.kt`, `ui/ai/ChatCells.kt` (drawn with views: no scripts, images or style sheets) | unit test; apksim, gallery | done |
| AI-41 | Under an answer: Copy the whole answer. | `BrowserMobileChat.js` 93-126; `BrowserMobileChatViewController.swift` 17-18 | `ui/ai/ChatCells.kt` | apksim, gallery: the button; what is copied not read back | partial |
| AI-42 | Under the last answer: Retry asks the same question again and replaces the answer. | `BrowserMobileChat.js` 93-126; `BrowserMobileChatViewController.swift` 19-25 | `data/ai/ChatThread.kt`, `ui/ai/ChatCells.kt` | unit test; apksim, gallery: the button | partial |
| AI-43 | A new question scrolls to the top edge (16 px under it) and the answer grows below. Nothing scrolls by itself when the person is more than 44 px above the end. | `BrowserMobileChat.js` 93-126 | `ui/ai/ChatView.kt` | apksim, gallery with a scripted model | done |
| AI-44 | ChatGPT gets the last 6 turns that ended without an error. | `BrowserMobileChatViewController.swift` 235-242 | `data/ai/ChatThread.kt` | unit test | done |
| AI-45 | Send turns into Stop while an answer comes. A stopped answer keeps its text and a note. | `BrowserMobileChatComposer.swift` 113-142; `BrowserMobileChatViewController.swift` 119-122, 279-287 | `data/ai/ChatThread.kt`, `ui/ai/ChatComposer.kt` | unit test; apksim, gallery with a scripted model | done |
| AI-46 | The chat field grows to 5 lines, at most a third of the screen. Its hint is "Ask a follow-up…". | `BrowserMobileChatComposer.swift` 51-55, 72-79; `BrowserMobileChatViewController.swift` 131-137 | `ui/ai/ChatComposer.kt` | apksim, gallery: one line | partial |
| AI-47 | The microphone in the chat field adds dictated text after the draft. Typing stops it. | `BrowserMobileChatComposer.swift` 59-66, 94-97, 129-138 | `ui/ai/ChatComposer.kt`, `ui/ai/DictationButton.kt` | apksim, gallery with a scripted voice: listening | partial |
| AI-48 | Cmd+Return (Ctrl+Enter) sends the message. | `BrowserMobileChatComposer.swift` 6-8 | `ui/ai/ChatComposer.kt` | apksim, gallery with a scripted model | done |
| AI-49 | Tapping the talk or pulling it down hides the keyboard. | `BrowserMobileChatViewController.swift` 94-97, 205 | `ui/ai/ChatView.kt` | — | partial |
| AI-50 | A link in a chat opens in a new tab. | `BrowserMobileChatViewController.swift` 191-203 | `ui/ai/ChatView.kt` | apksim, gallery with a scripted model | done |
| AI-51 | The chat's tab is named by its first question, 100 characters at most. | `BrowserMobileChatViewController.swift` 52 | `data/ai/ChatThread.kt` | unit test | partial |
| AI-52 | A chat cut off by a restart shows its last answer as stopped. | `BrowserMobileChatViewController.swift` 83-87 | `data/ai/ChatThread.kt` | unit test | done |
| AI-53 | A chat whose web process died draws its talk again. | `BrowserMobileChatViewController.swift` 182 | — | — | n/a: the talk is drawn with views, there is no web process |
| AI-54 | Android only: Gemini with the person's own Google AI Studio key answers chats and summaries. The key is checked before it is saved, kept encrypted and never shown again in full. The person can choose among the key's models. A key that is not saved says why: not a whole key, no free space, not stored. | — | `data/ai/Gemini.kt`, `data/ai/SecretStore.kt`, `ui/ai/AiProvidersScreen.kt` | unit test; apksim, gallery with a made-up Google | partial |

## Translation and Reader

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| TR-01 | A page translates in place, text arriving piece by piece. Choosing the row again, or during translation, puts the original text back. It stops if the page changes. | `BrowserMobilePhoneViewController.swift` 3330-3369 | `data/ai/PageTranslator.kt` | unit test | partial |
| TR-02 | Alert "Couldn't Translate" when the language is excluded in settings, the page is already in the target language, or the pair is not supported. Cancelling the language download shows nothing. | `BrowserMobilePhoneViewController.swift` 3371-3391 | `data/ai/PageTranslator.kt` | unit test | partial |
| TR-03 | Translate Into: App Language (default) or any supported language, with search. | `BrowserMobileTranslationSettings.swift` 44-81 | `TranslationScreen.kt`, `PageTranslator.kt` | apksim gallery, unit test | done |
| TR-04 | Never Translate list: the person's preferred system languages by default; Add Language adds one, swipe to delete removes one, and a removed system language stays removed. | `BrowserMobileTranslationSettings.swift` 83-95; `BrowserMobilePageTranslator.swift` 71-92 | `TranslationScreen.kt`, `PageTranslator.kt` | apksim gallery, unit test | partial |
| TR-05 | The page's language is found from the first 4000 characters of its text; the page's declared language counts only when that fails. | `BrowserMobilePageTranslator.swift` 95-108 | `data/ai/PageTranslator.kt`, `device-ai/MlKitTranslation.kt` | unit test | partial |
| TR-06 | Translation runs on the device. The system asks before downloading a language pair and keeps it. Android: ML Kit translation with its own model download prompt. | `BrowserMobilePageTranslator.swift` 113-130, 160-174 | `data/ai/PageTranslator.kt`, `device-ai/MlKitTranslation.kt` | unit test | partial |
| TR-07 | Reader Mode is offered only when Readability finds an article (100 characters, score 12), checked after each load. | `BrowserWebKitEngine.swift` 1173-1185; `BrowserMobilePageTools.js` 51-59 | — | — | todo |
| TR-08 | The reader shows the title (28 px bold), the author or site and host, then the text at 19 px in a column of at most 680 px, white or black by the system theme. | `BrowserMobilePageTools.js` 16-46, 66-123 | — | — | todo |
| TR-09 | A View Normal Page button on top of the reader leaves it. The page comes back untouched at its scroll place. | `BrowserMobilePageTools.js` 84-94, 125-132 | — | — | todo |
| TR-10 | The reader's text follows the tab's Page Zoom. | `BrowserWebKitEngine.swift` 679-686 | — | — | todo |
| TR-11 | Translation replaces text nodes and skips code, preformatted text, input fields, SVG, math, editable parts and anything marked `translate="no"` or `notranslate`. | `BrowserMobilePageTools.js` 136-188 | — | — | todo |
| TR-12 | Any new page in the tab ends the reader and the translation. | `BrowserWebKitEngine.swift` 1893-1916 | — | — | todo |

## Settings

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| ST-01 | Settings opens from the gear as a list with a Done button; its title is Settings. | `BrowserMobilePhoneSettingsViewController.swift` 204-208, 455-461 | `SettingsScreen.kt` | apksim | done |
| ST-02 | Downloads and Archive buttons sit side by side above the list, 40 pt capsules. Each turns off when the feature is not there. | `BrowserMobilePhoneSettingsViewController.swift` 900-947 | `SettingsScreen.kt` | apksim | done |
| ST-03 | Row: a white symbol on a 28 pt colored tile with 7 pt corners, 52 pt high, value on the right or subtitle under the title. A disabled row's tile is gray. | `BrowserMobilePhoneSettingsViewController.swift` 226-228, 254-303, 352-380 | `SettingsScreen.kt` | apksim | done |
| ST-04 | Footer of the last section: "OpenArc version (build)". | `BrowserMobilePhoneSettingsViewController.swift` 306-312 | `SettingsScreen.kt` | apksim | done |
| ST-05 | Privacy & Security opens its page. | `BrowserMobilePhoneSettingsViewController.swift` 465-477 | `SettingsScreen.kt` | apksim | done |
| ST-06 | Extensions opens the extension list. | `BrowserMobilePhoneSettingsViewController.swift` 478-484, 397-403 | `SettingsScreen.kt` | — | partial |
| ST-07 | Default Browser shows "OpenArc" when it is the default and opens the system's default apps page; the value refreshes on return. | `BrowserMobilePhoneSettingsViewController.swift` 92-121, 687-703, 949-959 | `SettingsScreen.kt` | — | partial |
| ST-08 | Change App Icon opens the icon picker. | `BrowserMobilePhoneSettingsViewController.swift` 487-497 | `SettingsScreen.kt` | apksim gallery; the app has no icon aliases yet | partial |
| ST-09 | Add to Home Screen opens the widget guide. | `BrowserMobilePhoneSettingsViewController.swift` 498-508 | `SettingsScreen.kt` | — | partial |
| ST-10 | Translation opens its settings page. | `BrowserMobilePhoneSettingsViewController.swift` 511-522 | `SettingsScreen.kt` | apksim gallery | done |
| ST-11 | Search Engine shows the current engine and opens a list: Google (default), Bing, Yahoo, DuckDuckGo, Ecosia, Brave, Qwant, Yandex, Baidu. | `BrowserMobilePhoneSettingsViewController.swift` 6-19, 523; `BrowserSearchEngine.swift` 7-16 | `SettingsScreen.kt` | apksim gallery | done |
| ST-12 | Site Search opens its page. | `BrowserMobilePhoneSettingsViewController.swift` 524-536 | `SettingsScreen.kt` | apksim | done |
| ST-13 | AI section, AI search provider list: OpenArc Chat; Websites: Google AI Mode (default), ChatGPT, Claude, Perplexity, Gemini, DeepSeek, Duck.ai, Brave, Kagi; Off. | `BrowserMobilePhoneSettingsViewController.swift` 539, 1118-1127; `BrowserMobileSearchProvider.swift` 5-45 | `SettingsScreen.kt` | apksim gallery | done |
| ST-14 | OpenArc Chat in that list shows ChatGPT, or the sign-in prompt, and the note "Chat with ChatGPT in an OpenArc tab. Conversations are saved on this device." | `BrowserMobilePhoneSettingsViewController.swift` 1152-1166 | `SettingsScreen.kt` | — | partial |
| ST-15 | Ask AI First switch, off by default, disabled when the provider is Off. | `BrowserMobilePhoneSettingsViewController.swift` 405-409, 540-546 | `SettingsScreen.kt` | — | partial |
| ST-16 | Page Summaries opens its page. | `BrowserMobilePhoneSettingsViewController.swift` 547-558 | `SettingsScreen.kt`, `ui/ai/AiProvidersScreen.kt` | apksim gallery | done |
| ST-17 | ChatGPT row shows Signed In or Sign In and opens the account page. | `BrowserMobilePhoneSettingsViewController.swift` 559-572 | `SettingsScreen.kt` | — | partial |
| ST-18 | Tab Layout is picked from a menu in place: Tab Cards or Grid. | `BrowserMobilePhoneSettingsViewController.swift` 575-595 | `SettingsScreen.kt` | apksim | done |
| ST-19 | Move Recent Tabs to End switch: on by default with Tab Cards, off with Grid, until set by hand. | `BrowserMobilePhoneSettingsViewController.swift` 596-602; `BrowserMobileTabLayout.swift` 39-41 | `SettingsScreen.kt` | apksim | done |
| ST-20 | Desktop Sites When Unfolded switch, foldables only, off by default. | `BrowserMobilePhoneSettingsViewController.swift` 437-445 | `SettingsScreen.kt`, `ui/shell/BrowserWindow.kt` | — | partial |
| ST-21 | Full Width switch, foldables only, off by default. | `BrowserMobilePhoneSettingsViewController.swift` 446-451 | `SettingsScreen.kt` | — | partial |
| ST-22 | Archive Inactive Tabs menu: Never, After 12 Hours, 1 Day, 3 Days, 7 Days, 30 Days. Disabled when it cannot be configured. | `BrowserMobilePhoneSettingsViewController.swift` 382-391, 805-818, 837-851 | `SettingsScreen.kt` | apksim | done |
| ST-23 | App language row shows the current language and opens the list. | `BrowserMobilePhoneSettingsViewController.swift` 605-617 | `SettingsScreen.kt` | apksim gallery | done |
| ST-24 | Voice Search opens the languages page. | `BrowserMobilePhoneSettingsViewController.swift` 618-629 | `SettingsScreen.kt` | apksim gallery | done |
| ST-25 | Auto-Open Keyboard switch, on by default. | `BrowserMobilePhoneSettingsViewController.swift` 21-34, 632-640 | `SettingsScreen.kt` | — | partial |
| ST-26 | Always Use System Player switch, off by default: "Videos fill the screen in the iOS player, not the site's". | `BrowserMobilePhoneSettingsViewController.swift` 36-61, 641-650 | `SettingsScreen.kt` | — | partial |
| ST-27 | Adaptive Dark Mode switch: "Light websites turn dark in Dark Mode". Open pages follow it at once. | `BrowserMobilePhoneSettingsViewController.swift` 651-660, 988-998 | `SettingsScreen.kt` | — | partial |
| ST-28 | Whisper Dictation shows On or Off and opens the key page. | `BrowserMobilePhoneSettingsViewController.swift` 174-180, 972-986 | `SettingsScreen.kt` | apksim gallery | done |
| ST-29 | Open App Links in… menu: Native App (default) or OpenArc. | `BrowserMobilePhoneSettingsViewController.swift` 63-76, 393-395, 853-879 | `SettingsScreen.kt` | apksim: the row; nothing reads the choice yet | partial |
| ST-30 | Clear Browsing Data… opens a sheet as high as its content. | `BrowserMobilePhoneSettingsViewController.swift` 664-672, 1047-1063 | `SettingsScreen.kt` | apksim | done |
| ST-31 | Export Data shares the addresses of open tabs, one per line, without private, blank and chat tabs. Nothing happens when there are none. | `BrowserMobilePhoneSettingsViewController.swift` 343-350, 673-682, 1034-1045 | `SettingsScreen.kt` | apksim | done |
| ST-32 | Account opens the account page; absent in a build without sync. | `BrowserMobilePhoneSettingsViewController.swift` 705-719 | `SettingsScreen.kt`, `ui/spaces/AccountScreen.kt` | apksim | partial |
| ST-33 | Release Notes closes Settings and opens `openarcbrowser.app/releases/` in a new tab. | `BrowserMobilePhoneSettingsViewController.swift` 721-725, 782-790 | `SettingsScreen.kt` | apksim | done |
| ST-34 | Rate OpenArc opens the store's review page and counts as a rating request. | `BrowserMobilePhoneSettingsViewController.swift` 726-737 | `SettingsScreen.kt` | — | partial |
| ST-35 | Contact the Team starts an email to support@openarcbrowser.app with the subject "OpenArc version (build), system version". | `BrowserMobilePhoneSettingsViewController.swift` 125-143, 738-745 | `SettingsScreen.kt` | — | partial |
| ST-36 | Show Onboarding closes Settings and shows the welcome again. | `BrowserMobilePhoneSettingsViewController.swift` 746-753, 792-799 | `SettingsScreen.kt` | apksim: the row; no welcome to show yet | partial |
| ST-37 | Privacy Policy opens in a new tab. | `BrowserMobilePhoneSettingsViewController.swift` 754-761 | `SettingsScreen.kt` | — | partial |
| ST-38 | Terms of Use opens in a new tab. | `BrowserMobilePhoneSettingsViewController.swift` 762-769 | `SettingsScreen.kt` | — | partial |
| ST-39 | Open Source Licenses opens the credits page. | `BrowserMobilePhoneSettingsViewController.swift` 770-777, 1065-1067 | `LicensesScreen.kt` | apksim gallery, unit test | done |
| ST-40 | Site Search page: a switch for the whole feature, on by default, with the note "Type a shortcut, then tap the site or press space twice." | `BrowserMobileSiteSearchViewController.swift` 46-52, 60-68 | `SiteSearchScreen.kt` | apksim | done |
| ST-41 | Site Search: Restore Defaults brings the hidden built-in sites back. | `BrowserMobileSiteSearchViewController.swift` 70-74, 81-87 | `SiteSearchScreen.kt` | apksim | partial |
| ST-42 | Site Search: a filter field over both lists matches name and shortcut. | `BrowserMobileSiteSearchViewController.swift` 21-24, 171-177 | `SiteSearchScreen.kt` | apksim | done |
| ST-43 | Site Search: Add opens a form with Name, Shortcut and URL with `%s`. Save stays off until the name is set, the shortcut is free and has no spaces, and the URL is usable. | `BrowserMobileSiteSearchViewController.swift` 88-139 | `SiteSearchScreen.kt` | apksim | done |
| ST-44 | Site Search: a tap on a site edits it; editing a built-in one saves a custom copy. | `BrowserMobileSiteSearchViewController.swift` 88-121 | `SiteSearchScreen.kt` | apksim | partial |
| ST-45 | Site Search: swipe to delete removes a custom site and hides a built-in one. | `BrowserMobileSiteSearchViewController.swift` 141-160 | `SiteSearchScreen.kt` | apksim | partial |
| ST-46 | App icons: Original, Candy, Neon, Hologram, Sunset, Sticker, Monochrome, Hologram Monochrome, each with a light and a dark look. On Android they are activity aliases, and the launcher may take seconds to redraw. | `BrowserMobileAppIcon.swift` 8-50 | `AppIconScreen.kt` | apksim gallery | partial |
| ST-47 | App Icon picker: a 236 pt sheet, a row of 64 pt icons to scroll, a ring and a check under the chosen one, a Close button. | `BrowserMobileAppIconViewController.swift` 92-159 | `AppIconScreen.kt` | apksim gallery | done |
| ST-48 | Choosing an icon marks it at once; if the system refuses, the mark returns to the real one. The system shows its own confirmation. | `BrowserMobileAppIcon.swift` 58-70; `BrowserMobileAppIconViewController.swift` 161-173 | `AppIconScreen.kt` | apksim gallery | partial |
| ST-49 | Licenses: one row per project from the bundled credits, sorted by name; a tap shows its notice without touching website data. | `BrowserMobileLicensesViewController.swift` 18-73 | `LicensesScreen.kt` | apksim gallery, unit test | done |
| ST-50 | Clear Data sheet: switches Clear History, Clear Cache, Clear Cookies and Site Data, all on. Clear turns off when none is on. On Android Clear History forgets the saved history of tabs without a page too. | `BrowserMobileClearDataViewController.swift` 7-17, 60-98, 140-142 | `ClearDataScreen.kt` | apksim; unit test of `forgetHistory` | done |
| ST-51 | Clear Cache removes the disk, memory, fetch and offline application caches. | `BrowserMobileClearDataViewController.swift` 123-135 | `ClearDataScreen.kt`, `WebViewEngine.kt`, `ChromiumEngine.kt` | — | partial |
| ST-52 | Clear Cookies and Site Data removes every other kind of website data. | `BrowserMobileClearDataViewController.swift` 134 | `ClearDataScreen.kt` | apksim | done |
| ST-53 | Clear History removes recent searches of sites' fields and every tab's back and forward list. | `BrowserMobileClearDataViewController.swift` 131-133, 155 | `ClearDataScreen.kt`, `WebViewEngine.kt`, `ChromiumEngine.kt` | — | partial |
| ST-54 | While clearing, the button shows a spinner, the switches lock and the sheet cannot be dismissed; it closes when done. | `BrowserMobileClearDataViewController.swift` 144-158 | `ClearDataScreen.kt` | apksim gallery | done |
| ST-55 | Add to Home Screen page: two swipeable previews of the widgets with a page indicator, three numbered steps and Done. Android can offer the system's pin widget dialog instead of the steps. | `BrowserMobileHomeScreenViewController.swift` 9-127, 166-172 | — | — | todo |
| ST-56 | Voice Search page: Keyboard Language (default), added languages, Add Language…; the checked one is what the microphone listens in. | `BrowserMobileLanguagesViewController.swift` 66-155 | `LanguageScreens.kt` | apksim gallery | done |
| ST-57 | Voice Search: swipe a language to Remove it; removing the checked one returns to Keyboard Language. | `BrowserMobileLanguagesViewController.swift` 39-44, 157-170 | `LanguageScreens.kt` | — | partial |
| ST-58 | Add Language lists the languages the speech recognizer supports minus the added ones, by name with the native name below; search matches name, native name or code. Choosing one adds and checks it. | `BrowserMobileLanguagesViewController.swift` 183-262 | `LanguageScreens.kt` | apksim gallery | done |
| ST-59 | Whisper Dictation page: a hidden field for an OpenAI key ("sk-…") saved as it is typed. A key that is not saved says why. | `BrowserMobileWhisperKeyViewController.swift` 30-47, 119-129 | `ui/ai/AiProvidersScreen.kt` (saved with a button, not as it is typed) | apksim, gallery: the page, a full disk | partial |
| ST-60 | Whisper: Create an OpenAI API Key opens OpenAI's key page in an in-app browser tab. | `BrowserMobileWhisperKeyViewController.swift` 70-77, 99-108 | `ui/ai/AiProvidersScreen.kt` | — | partial |
| ST-61 | Whisper: Remove Key shows only while a key is saved. | `BrowserMobileWhisperKeyViewController.swift` 49-53, 89-94, 110-112 | `ui/ai/AiProvidersScreen.kt` | apksim, gallery: hidden without a key | partial |
| ST-62 | Website Data: a list of sites with the kinds of data they keep, a count, and a search field. | `BrowserMobilePrivacySettings.swift` 271-334 | `WebsiteDataScreen.kt` | apksim gallery | done |
| ST-63 | Website Data: a tap or a swipe asks "Remove this site's stored data? You may be signed out." and removes it. | `BrowserMobilePrivacySettings.swift` 321-328, 346-365 | `WebsiteDataScreen.kt` | apksim gallery | done |
| ST-64 | Website Data: the trash button asks "Clear Website Data?" and removes the data of all sites. Tabs stay. | `BrowserMobilePrivacySettings.swift` 286-289, 346-365 | `WebsiteDataScreen.kt` | — | partial |
| ST-65 | Site Settings sheet, dark, titled with "HOST SETTINGS" over its first section, with Done. | `BrowserMobileSiteSettingsViewController.swift` 52-87, 131-133 | `SiteSettingsScreen.kt` | apksim | done |
| ST-66 | Site Settings: Adaptive Dark Mode for this site. Turning it on for a site while the global switch is off turns the global switch on. | `BrowserMobileSiteSettingsViewController.swift` 96-104, 145-150; `BrowserSiteDarkMode.swift` 73-88 | `SiteSettingsScreen.kt`, `SiteChoices.kt` | unit test | partial |
| ST-67 | Site Settings: Collapse Bottom Bar for this site, on by default. | `BrowserMobileSiteSettingsViewController.swift` 8-22, 89-94, 151-156 | `SiteSettingsScreen.kt`, `SiteChoices.kt` | — | partial |
| ST-68 | Site Settings: App Settings opens the app's Settings. | `BrowserMobileSiteSettingsViewController.swift` 157-164, 171-175 | `SiteSettingsScreen.kt` | apksim gallery | done |

## System integration

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| SY-01 | Widget and shortcut link `openarc://search`: opens search in a new tab with the keyboard. Any presented sheet is dismissed first. | `BrowserMobilePhoneViewController.swift` 3399-3416; `BrowserMobileAppLink.swift` 9-10 | `AppLink.kt`, `AppRequest.kt`, `ui/shell/BrowserWindow.kt` | unit test; apksim, also over an open sheet | done |
| SY-02 | `openarc://voice-search`: opens search and starts dictation. | `BrowserMobilePhoneViewController.swift` 3413-3415; `BrowserMobileAppLink.swift` 11-12 | `AppLink.kt`, `AppRequest.kt`, `ui/shell/BrowserWindow.kt` | unit test; apksim: search opens and says the phone has no recognizer | partial |
| SY-03 | `openarc://new-tab`: opens search for a new tab. | `BrowserMobilePhoneViewController.swift` 3410-3412; `BrowserMobileAppLink.swift` 13-14 | `AppLink.kt`, `AppRequest.kt`, `ui/shell/BrowserWindow.kt` | unit test; apksim, also over an open sheet | done |
| SY-04 | `openarc://app-icon`: opens the app icon picker over the browser. | `BrowserMobilePhoneViewController.swift` 3405-3409; `BrowserMobileAppLink.swift` 15-16 | `AppLink.kt`, `AppRequest.kt`, `ui/shell/BrowserWindow.kt` | unit test, apksim | done |
| SY-05 | An `http` or `https` link from another app opens as a new tab and closes any sheet, switcher, menu or search. Links that arrive before the tabs are restored wait. | `SceneDelegate.swift` 20-24, 72-81, 118-130; `BrowserMobilePhoneViewController.swift` 679-684, 1816-1824 | `AppRequest.kt`, `BrowserWorkspace.kt` | unit test; apksim, also over a sheet and before the tabs are restored | done |
| SY-06 | App icon quick action Search. | `OpenArciOS-Info.plist` 25-32; `SceneDelegate.swift` 83-98 | `ui/system/Shortcuts.kt` | unit test; no launcher in apksim | partial |
| SY-07 | App icon quick action Voice Search. | `OpenArciOS-Info.plist` 33-40; `SceneDelegate.swift` 83-98 | `ui/system/Shortcuts.kt` | unit test; no launcher in apksim | partial |
| SY-08 | App icon quick action Change App Icon. | `OpenArciOS-Info.plist` 41-48; `SceneDelegate.swift` 83-98 | `ui/system/Shortcuts.kt`, `ui/settings/AppIconScreen.kt`, `Android/browser/src/main/res` | unit test for the shortcut; apksim: the picker, a change keeps the window | partial |
| SY-09 | Rating request: 2 s after a regular tab is closed in the switcher, if nothing is presented, search is not private and the window is in front. Any new action cancels it. Android uses In-App Review. | `BrowserMobilePhoneViewController.swift` 2827-2839 | `ui/system/Review.kt`, `ui/shell/Switching.kt` | compiled; asks nothing without the store's review library | partial |
| SY-10 | The app declares the web browser role for `http` and `https`. On Android: `ROLE_BROWSER` and VIEW intent filters. | `OpenArciOS-Info.plist` 50-60; `OpenArciOS.entitlements` 9-10 | `Android/browser/src/main/AndroidManifest.xml`, `ui/system/DefaultBrowser.kt` | unit test of the filters; apksim has no role | partial |
| SY-11 | Home screen widget "Search" in small and medium sizes: logo 30 pt, search field, Voice Search and New Tab buttons. On Android an `AppWidgetProvider` with `RemoteViews`. It never refreshes. | `OpenArcWidgets.swift` 18-38, 42-54 | `ui/system/SearchWidget.kt`, `Android/ui/src/main/res/layout/widget_search.xml` | gallery in apksim: `RemoteViews.apply`; not on a home screen | partial |
| SY-12 | Small widget: logo and search field on top, two round buttons (44 pt, icons only) under it. | `OpenArcWidgets.swift` 76-93 | `ui/system/SearchWidget.kt` | gallery in apksim at 110 and 170 dp (no logo under 160 dp); not on a home screen | partial |
| SY-13 | Medium widget: logo and field with a microphone glyph on top, two labeled pills under it. The microphone in the field is decoration; the whole field opens search. | `OpenArcWidgets.swift` 95-113, 128-144 | `ui/system/SearchWidget.kt` | gallery in apksim at 310 (icons only) and 370 dp, light, dark, right to left; not on a home screen | partial |
| SY-14 | Tinted Home Screen: the widget logo draws desaturated. On Android the `RemoteViews` layout takes the system's dynamic colors. | `OpenArcWidgets.swift` 115-126 | `Android/ui/src/main/res/values-v31`, `values-night-v31` | gallery in apksim: the system's dynamic colors; the logo keeps its own | partial |
| SY-15 | Launch work: load the content blocker, load installed extensions, share the ChatGPT registration if needed. | `AppDelegate.swift` 6-13 | `BrowserProcess.kt` | read: the blocker and the extensions load there; sharing a registration between apps is for iOS only | partial |
| SY-16 | A tapped `https` link to another host in the main frame may open in the app that claims it. Links within a site, typed addresses and redirects a page starts by itself stay in the tab. | `BrowserMobilePhoneSettingsViewController.swift` 78-86 | `engine/page/OtherApps.kt`, `PageQuestions.kt` | unit test; apksim: a link no app claims stays in the tab | partial |
| SY-17 | Rating request is due after 3 different days of use, once per app version and at most every 125 days. All windows share the count. | `BrowserMobileReview.swift` 23-45 | `data/system/ReviewRules.kt` | unit test | partial |
| SY-18 | A page's link to another app asks "Open this page in “App Store”?" (also Phone, FaceTime, Mail, Messages, Maps) or "Open this page in another app?", with Cancel and Open. Android names the app its intent resolves to. | `BrowserMobileOtherAppAddress.swift` 32-45; `BrowserMobileJavaScriptDialogPresenter.swift` 84-86 | `engine/page/OtherApps.kt`, `PageQuestions.kt` | unit test for the app's name; apksim: the question without a name, Cancel and Open | partial |
| SY-19 | A tap on a phone, FaceTime, mail or message link opens the app without asking. | `BrowserMobileOtherAppAddress.swift` 17, 26-28 | `engine/page/OtherApps.kt`, `PageQuestions.kt` | unit test; apksim: no question | partial |
| SY-20 | Schemes the browser keeps: http, https, about, data, blob, file, javascript, ftp, ws, wss, view-source and webkit ones. | `BrowserMobileOtherAppAddress.swift` 11-22 | `engine/page/OtherApps.kt`, `PageQuestions.kt` | unit test, apksim | done |
| SY-21 | Two links to other apps in a row (an app link, then a store page) ask once: Open tries the first and falls back to the second. | `BrowserWebKitEngine.swift` 1262-1291, 438-443 | `engine/page/OtherApps.kt`, `PageQuestions.kt` | unit test for the order; apksim: one question, Cancel ends both | partial |
| SY-22 | A page of one tab never asks to open an app while another tab is in front. | `BrowserWebKitEngine.swift` 1273-1275 | `engine/page/OtherApps.kt`, `PageQuestions.kt` | apksim: silent with another tab in front, asks in front | done |

## Onboarding and tips

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| ON-01 | A tip comes when a web page finishes loading in browsing mode with the bar expanded and nothing presented. It closes when anything opens, on a tab change, a swipe, the voice assistant or when the bar starts to collapse. Android: a tip due on a store page waits for the next page, so it does not cover Add to OpenArc. | `BrowserMobilePhoneViewController.swift` 98-99, 3247-3316 | `ui/tips/Tips.kt` | apksim: after a load, closed by scrolling and by the menu; gallery: waits on a store page; tab change and voice not seen | partial |
| ON-02 | Onboarding is presented after a cold launch that carries no link. | `SceneDelegate.swift` 59-63 | `ui/shell/BrowserWindow.kt` | apksim: a launch without a link; one with a link not seen | partial |
| ON-03 | Tips teach the bar's gestures, six in a fixed order, each shown once. The next one comes after 2 more loaded pages. | `BrowserMobileTips.swift` 9-93 | `ui/tips/Tips.kt` | apksim, one at a time; unit test | done |
| ON-04 | Tip 1: "Swipe the bar to switch tabs", ring on New Tab. | `BrowserMobileTips.swift` 34-38 | `ui/tips/Tips.kt` | apksim | done |
| ON-05 | Tip 2: "Search from anywhere", swipe up on the bar or tap plus, ring on New Tab. | `BrowserMobileTips.swift` 39-43 | `ui/tips/Tips.kt` | apksim | done |
| ON-06 | Tip 3: "Pin your favorite sites for quick access", ring on the page menu. | `BrowserMobileTips.swift` 44-48 | `ui/tips/Tips.kt` | apksim | done |
| ON-07 | Tip 4: "Ask about the page out loud", hold plus and speak, ring on New Tab. | `BrowserMobileTips.swift` 49-53 | `ui/tips/Tips.kt` | apksim | done |
| ON-08 | Tip 5: "Close a tab with a swipe", glow at the left edge, no ring. On Android the text and target follow the gesture that replaces the edge swipe. | `BrowserMobileTips.swift` 54-58 | `ui/tips/Tips.kt` | apksim; "Back from anywhere", a swipe from either side or Back | done |
| ON-09 | Tip 6: "Switch between your Spaces", hold the tab stack, ring on it. | `BrowserMobileTips.swift` 59-63 | `ui/tips/Tips.kt` | apksim | done |
| ON-10 | Tip look: a dark card at most 400 pt wide, 20 pt corners, 31.5 pt above the controls' middle, a "TIP 3/6" capsule over it, a 3.5 pt white ring around the control and a blue and pink glow. | `BrowserMobileTips.swift` 106-133, 170-285, 345-409 | `ui/tips/TipView.kt` | apksim | done |
| ON-11 | Only the tip's card takes touches; the page and the bar stay usable. | `BrowserMobileTips.swift` 280-284 | `ui/tips/TipView.kt` | apksim: the page scrolls, the menu opens | done |
| ON-12 | A tip rises 12 pt while fading in over 0.35 s and fades out in 0.2 s. Its cross (44 pt area) closes it. | `BrowserMobileTips.swift` 201-212, 312-340 | `ui/tips/TipView.kt` | apksim: the cross; the motion not measured | partial |
| ON-13 | Onboarding shows once on the first launch, full screen with a cross dissolve, always in light colors. | `BrowserMobileOnboardingViewController.swift` 7-18, 66-73, 92-96 | `ui/onboarding/Onboarding.kt` | apksim | done |
| ON-14 | Steps: welcome, tour, search, icon, blocking, default browser (only when the build can be one), done. They change with a 0.25 s fade, or at once with Reduce Motion. | `BrowserMobileOnboardingViewController.swift` 20-23, 98-131 | `ui/onboarding/Onboarding.kt` | apksim, unit test; Reduce Motion not seen | partial |
| ON-15 | Welcome: blue field with grain, the arch mark, "Set Up OpenArc" and Skip. Skip on any step ends onboarding for good. | `BrowserMobileOnboardingViewController.swift` 107-110, 135-141, 194-232, 551-592 | `ui/onboarding/Onboarding.kt`, `ui/onboarding/OnboardingArt.kt` | apksim | done |
| ON-16 | Tour "Made for one hand": four cards about the bar swipe, Spaces, the archive and the edge swipe. On Android the last card speaks of the system Back gesture. | `BrowserMobileOnboardingViewController.swift` 142-147, 304-349 | `ui/onboarding/Onboarding.kt` | apksim | done |
| ON-17 | Search step: pickers for the search engine and the AI search provider. | `BrowserMobileOnboardingViewController.swift` 148-153, 387-434 | `ui/onboarding/Onboarding.kt` | apksim | done |
| ON-18 | Icon step: eight icons in rows of four, 62 pt; a tap changes the icon at once. | `BrowserMobileOnboardingViewController.swift` 154-159, 351-385 | `ui/onboarding/Onboarding.kt` | apksim: the choice; the launcher needs a device | partial |
| ON-19 | Blocking step "Pages without the noise": switches for ads, cookie banners and trackers, and a button More Block Lists that opens that page. | `BrowserMobileOnboardingViewController.swift` 160-167, 436-485 | `ui/onboarding/Onboarding.kt` | apksim | done |
| ON-20 | Default browser step: the action opens the system settings and moves on; Not Now moves on. On Android the role request dialog replaces the settings page. | `BrowserMobileOnboardingViewController.swift` 168-179 | `ui/onboarding/Onboarding.kt`, `ui/system/DefaultBrowser.kt` | apksim: Not Now, and moving on where there is no dialog; the role dialog needs an emulator | partial |
| ON-21 | Done step: "Swipe the bar at the bottom to switch tabs, or tap it to search." | `BrowserMobileOnboardingViewController.swift` 180-186 | `ui/onboarding/Onboarding.kt` | apksim | done |

## Localization

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| LO-01 | Changing the app language in Settings refreshes the bar, error view, page menu and search at once, without a restart. | `BrowserMobilePhoneViewController.swift` 709-717 | `AppLanguage.kt` | apksim gallery | partial |
| LO-02 | An open Settings redraws in the new language as soon as it is chosen. | `BrowserMobilePhoneSettingsViewController.swift` 222-224, 455-456 | `AppLanguage.kt` | apksim gallery | partial |
| LO-03 | Languages list: System (with its name) first, then every bundled language by its own name, with search by name in the current language, English or by code. | `BrowserMobileAppLanguageViewController.swift` 5-66; `BrowserAppLanguage.swift` 18-20, 48-74 | `LanguageScreens.kt`, `AppLanguage.kt` | apksim gallery, unit test | done |
| LO-04 | No match in the languages list shows the system's empty search state. | `BrowserMobileAppLanguageViewController.swift` 34-39 | `LanguageScreens.kt`, `AppLanguage.kt` | apksim gallery, unit test | done |
| LO-05 | Choosing a language switches all strings at once without a restart; System returns to the device's language. Android 13 and later: per-app languages through LocaleManager. | `BrowserAppLanguage.swift` 76-92 | `AppLanguage.kt` | apksim gallery, unit test | partial |
| LO-06 | The app ships in 50 languages: ar, bn, ca, cs, da, de, el, en, en-AU, en-CA, en-GB, es, es-MX, fi, fr, fr-CA, gu, he, hi, hr, hu, id, it, ja, kn, ko, ml, mr, ms, nb, nl, or, pa, pl, pt-BR, pt-PT, ro, ru, sk, sl, sv, ta, te, th, tr, uk, ur, vi, zh-Hans, zh-Hant. English is the fallback. | `BrowserAppLanguage.swift` 11-21, 44-48 | `AppLanguage.kt` | unit test | done |
| LO-07 | Arabic, Hebrew and Urdu mirror the interface when the app starts in that language. A switch inside Settings changes the strings at once and leaves the layout direction as it was. Android mirrors through the per-app locale. | `BrowserAppLanguage.swift` 23-31, 76-92 | `AppLanguage.kt` | apksim gallery, unit test | partial |
| LO-08 | The system's permission questions are translated too. The app icon quick actions are English only; Android can translate its shortcuts. | `OpenArciOS-Info.plist` 25-48, 78-87 | — | — | todo |

## Accessibility

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| AX-01 | The widget's round buttons have the labels Voice Search and New Tab; the logo and field microphone are hidden from the screen reader. | `OpenArcWidgets.swift` 125, 134, 151 | `res/layout/widget_search.xml` | by reading | partial |
| AX-02 | The area outside an open panel is a button labeled Close. | `BrowserMobilePhoneViewController.swift` 1326-1332 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim: TalkBack's tree | done |
| AX-03 | Empty state texts scale with the system font size. | `BrowserMobilePhoneViewController.swift` 1036-1044 | — | — | todo |
| AX-04 | Page menu zoom buttons read Smaller Text and Larger Text with the value "N%"; the row itself is not an element. | `BrowserMobilePagePanel.swift` 457-459, 541, 550-558 | `ui/search/PagePanel.kt` | apksim: TalkBack's tree, without the value | partial |
| AX-05 | The address reads "Not Secure, host" on an `http` page. | `BrowserMobilePagePanel.swift` 343-345 | `ui/search/PagePanel.kt` | apksim: TalkBack's tree | done |
| AX-06 | Bar labels: Tabs, New Tab, Page Menu, Spaces, Settings. | `BrowserMobilePhoneBarView.swift` 211-217 | `ui/shell/BrowserWindow.kt`, `ui/shell/BarView.kt` | apksim: TalkBack's tree | done |
| AX-07 | A toast is announced by the screen reader. | `BrowserMobileToast.swift` 62 | `ui/shell/Toasts.kt`, `ui/shell/LoadErrorView.kt`, `ui/shell/HomeLogo.kt` | — | partial |
| AX-08 | A download toast reads "file, state"; its cross reads Close. | `BrowserMobileDownloadToasts.swift` 166-168, 196 | `ui/shell/Toasts.kt`, `ui/shell/LoadErrorView.kt`, `ui/shell/HomeLogo.kt` | — | partial |
| AX-09 | A tab card is a button that reads its title, "title, Incognito" for a private tab, with the action Close Tab. Android also takes a keyboard: arrows, Enter, Delete and Menu. | `BrowserMobileTabSwitcherView.swift` 1048-1058, 1114-1123 | `ui/switcher/TabAccess.kt` | apksim: TalkBack's tree | done |
| AX-10 | With Reduce Motion a closing grid tile only fades, in 0.15 s. On Android a closing card is gone at once: without animations there are no fades either. | `BrowserMobileTabSwitcherView.swift` 727-752 | `ui/switcher/Glide.kt` | apksim | done |
| AX-11 | "Loading Error" is a heading; the face is skipped. | `BrowserMobileLoadErrorView.swift` 71, 165 | `ui/shell/Toasts.kt`, `ui/shell/LoadErrorView.kt`, `ui/shell/HomeLogo.kt` | — | partial |
| AX-12 | The tip's cross reads Close. | `BrowserMobileTips.swift` 210 | `ui/tips/TipView.kt` | apksim: TalkBack's tree | done |
| AX-13 | The home logo is skipped by the screen reader. | `BrowserMobileHomeLogo.swift` 58 | `ui/shell/Toasts.kt`, `ui/shell/LoadErrorView.kt`, `ui/shell/HomeLogo.kt` | — | partial |
| AX-14 | Each onboarding step announces a screen change, its title is a heading, tour cards read as one element and texts scale with the system size. | `BrowserMobileOnboardingViewController.swift` 123-130, 200, 252, 341-342, 498-499 | `ui/onboarding/Onboarding.kt` | apksim: TalkBack's tree, font scale 2 | done |
| AX-15 | An icon tile reads its name and whether it is selected. | `BrowserMobileAppIconViewController.swift` 55-58, 86 | `ui/settings/AppIconScreen.kt` | apksim: TalkBack's tree | done |
| AX-16 | Widget previews read "Small widget: search, Voice Search and New Tab" and the same for Medium; steps read "1. text". | `BrowserMobileHomeScreenViewController.swift` 139-164, 201-204 | — | — | todo |
| AX-17 | A folder in the Spaces sheet reads Expanded or Collapsed. | `BrowserMobileTabsViewController.swift` 1256-1258 | `ui/spaces/SpacePage.kt` | apksim: TalkBack's tree | done |
| AX-18 | The open tab's row and the current Space's button are marked selected. | `BrowserMobileTabsViewController.swift` 1247; `BrowserMobileSpaceBar.swift` 184-185 | `ui/spaces/SpacePage.kt`, `ui/spaces/SpaceStrip.kt` | apksim: TalkBack's tree | done |
| AX-19 | Reduce Motion stops the Space strip's springs and lens and the folder's swing. | `BrowserMobileSpaceBar.swift` 340-349; `BrowserMobileSpaceLens.swift` 268; `BrowserMobileFolderIconView.swift` 157-162 | `ui/kit/Spring.kt`, `ui/spaces/FolderIcon.kt` | — | partial |
| AX-20 | An archive row reads its date and time and the hint "Restore Tab". With accessibility text sizes its lines wrap instead of cutting off. | `BrowserMobileArchiveViewController.swift` 243-256 | `ui/spaces/ArchiveScreen.kt`, `ui/kit/ListScreen.kt` | apksim: font scale 2; the spoken text by reading | partial |
| AX-21 | A download row has a Delete accessibility action and reads "Completed" before its size. | `BrowserMobileDownloadsViewController.swift` 717-727, 820-823 | `ui/spaces/DownloadsScreen.kt`, `ui/kit/ListScreen.kt` | by reading | partial |
| AX-22 | The chat and summary follow Reduce Motion. The escape gesture closes the summary and opens the tabs from a chat. | `BrowserMobileAnswerViewController.swift` 17, 65-98, 79-82; `BrowserMobileChatViewController.swift` 152-156 | `ui/ai/AnswerOverlay.kt`, `ui/ai/ChatCells.kt`, `ui/ai/VoiceAssistantView.kt` | apksim: Back closes the summary | partial |

## Private tabs

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| PR-01 | Editing a private tab's address keeps search private. Search remembers the Incognito switch per window. | `BrowserMobilePhoneViewController.swift` 1867-1869 | `ui/shell/Panels.kt`, `SearchPanel.kt` | — | partial |
| PR-02 | Eyes in the field switch the search to Incognito: the label slides out, the panel darkens by 0.57 and the microphone goes, stopping dictation. | `BrowserMobileSearchPanel.swift` 208-216, 390-395, 761-842 | `SearchField.kt`, `SearchPanel.kt` | apksim | done |
| PR-03 | In Incognito the suggestions give way to "You're browsing Incognito". No web suggestions are asked and there is no Ask AI. | `BrowserMobileSearchPanel.swift` 964-968, 1040-1043, 1067-1081 | `SearchField.kt`, `SearchPanel.kt` | apksim | done |
| PR-04 | A private tab's card shows eyes before its title. | `BrowserMobileTabSwitcherView.swift` 19-20, 999-1001, 1078-1080 | `ui/switcher/TabCard.kt` | apksim | done |
| PR-05 | A private tab's picture stays in memory only. | `BrowserMobileTabThumbnails.swift` 50-52, 70-77 | `ui/switcher/Thumbnails.kt` | unit test | done |
| PR-06 | A private tab never requests or saves a site icon. | `BrowserMobileFavicons.swift` 141-145 | `ui/switcher/Favicons.kt` | — | partial |
| PR-07 | Open Adult Sites Privately switch, off by default: known adult hosts open in private tabs once the list is downloaded. Open tabs and the archive stay as they are. | `BrowserMobilePrivacySettings.swift` 96-99, 152-153; `BrowserMobilePrivacy.swift` 125-128 | `data/privacy/Privacy.kt`, `BrowserWorkspace.kt`, `ChromiumPage.kt` | unit test: the rule and typed addresses; a link in a page only compiled | partial |
| PR-08 | Private tabs share one in-memory store, separate from regular tabs. It is dropped when the last private tab closes. | `BrowserWebKitEngine.swift` 469-474, 550-567 | `ChromiumPageEngine.kt`: Chromium's off-the-record profile | —; compiled only | partial |
| PR-09 | A window opened by a private page is private; links opened from it too. | `BrowserWebKitEngine.swift` 925-939; `BrowserMobileWorkspace.swift` 312-320, 1187-1204 | `BrowserWorkspace.kt` | unit test | partial |
| PR-10 | Private tabs have no extensions and never open links in other apps by themselves. | `BrowserWebKitEngine.swift` 1323-1326, 1561-1569, 1812-1818 | `ChromiumPage.kt`; Chromium keeps extensions out of private tabs | —; compiled only | partial |
| PR-11 | Private tabs are never saved, synced, archived or restored; the window reopens on the last regular tab. | `BrowserMobileWorkspace.swift` 52-57, 670-683, 891-895, 1360-1370 | `BrowserWorkspace.kt` | unit test | partial |
| PR-12 | A private tab cannot be pinned. | `BrowserMobileWorkspace.swift` 248-264 | `BrowserWorkspace.kt` | unit test | partial |

## Session restore

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| SR-01 | Each window keeps its own state; a window the user discards releases its pages. | `AppDelegate.swift` 15-17 | `BrowserSession.kt`, `ui/shell/BrowserWindow.kt` | — | partial |
| SR-02 | On going to the background the window's pending writes are flushed. | `SceneDelegate.swift` 101-115 | `BrowserSession.kt`, `ui/shell/BrowserWindow.kt` | — | partial |
| SR-03 | While tabs come back the screen stays dark under the bar. After 1 s it shows "Opening your tabs" and "Restoring this window's session…". | `BrowserMobilePhoneViewController.swift` 1091-1103 | `BrowserSession.kt`, `ui/shell/BrowserWindow.kt` | — | partial |
| SR-04 | Each window keeps its selected tab, Space, order of recent tabs and switcher order; private tabs are left out. | `BrowserMobileWorkspace.swift` 41-66, 891-895, 1050-1056 | `WindowMemory.kt`, `BrowserWorkspace.kt` | unit test | partial |
| SR-05 | On launch only the selected tab loads. Others load when first shown. | `BrowserWebKitEngine.swift` 476-504; `BrowserMobileWorkspace.swift` 903-946, 1003-1031 | `BrowserWorkspace.kt`, `ui/shell/BrowserWindow.kt` | unit test, apksim | done |
| SR-06 | Back and forward history is not restored after a relaunch, only the address and title. Android restores the history too. | `BrowserMobileWorkspace.swift` 957-983, 1360-1370 | `PageStates.kt`, `BrowserWorkspace.kt` | unit test | partial |
| SR-07 | A window whose saved tab is gone opens its most recent existing tab, else the newest one. | `BrowserMobileWorkspace.swift` 927-929 | `BrowserWorkspace.kt` | unit test | partial |
| SR-08 | Links that come from other apps before the tabs are back wait and open after. | `BrowserMobileWorkspace.swift` 480-494, 897-901 | `BrowserWorkspace.kt` | unit test | partial |
| SR-09 | With no tabs left the window gets a blank tab, which is the home. | `BrowserMobileWorkspace.swift` 1035-1048 | `BrowserWorkspace.kt` | unit test | partial |
| SR-10 | All windows share one profile: tabs, Spaces, archive and downloads. A tab opened in one window shows in all. | `BrowserMobileProfileRegistry.swift` 99-136; `BrowserMobileProfileDocument.swift` 394-399 | `ProfileDocument.kt`, `BrowserWorkspace.kt` | unit test | partial |
| SR-11 | A window that closes keeps its pages alive until the person discards it. | `BrowserMobileSceneSessions.swift` 67-150 | — | — | todo |
| SR-12 | Up to 32 writes or 32 MB wait in memory when the database cannot be written. Past that editing stops and the window must stay open. Android counts writes only: an edit waits as a small function, not as a copy of the profile. | `BrowserMobileProfileDocument.swift` 128-129, 875-939 | `ProfileDocument.kt` | unit test | done |
| SR-13 | Tabs of the old file format are moved once into Spaces named "Imported Window N". Android has no such old data. | `BrowserMobileProfileRegistry.swift` 34-82, 114-118 | — | — | todo |

## Large and foldable windows

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| LA-01 | With Full Width on (foldable only) the page ignores the safe area and the status bar hides in browsing and the page menu. | `BrowserMobilePhoneViewController.swift` 74-78, 370-374 | `ui/shell/BrowserWindow.kt` | — | partial |
| LA-02 | On an unfolded inner display (shorter side at least 600 pt) the switcher ignores the side insets. Android: a window at least 600 dp both ways. | `BrowserMobilePhoneViewController.swift` 376-387 | `ui/switcher/TabPlaces.kt`, `ui/switcher/TabSwitcher.kt` | unit test; apksim, gallery: FoldI with a camera at the side | done |
| LA-03 | Resizing, folding or rotating relays out an open panel, search card, page and switcher in place, with a second look at the status corner 0.5 s later. | `BrowserMobilePhoneViewController.swift` 539-581, 820-835 | `ui/shell/BrowserWindow.kt`, `ui/shell/Panels.kt` | apksim: fold, unfold, rotate and resize with each panel and screen open | done |
| LA-04 | The status corner (camera and clock block on a foldable) keeps the bar's controls at the screen edges when it ends above the bar; the status bar hides in search and the switcher. On Android use display cutouts and WindowInsets. | `BrowserMobilePhoneViewController.swift` 311-321, 619-621, 758-776 | `ui/shell/BarView.kt`, `ui/shell/BrowserWindow.kt` | apksim: landscape bars; gallery: a camera at the top and the sides | done |
| LA-05 | The load error's text centers on the whole window beside a camera column while at least 240 pt fit, otherwise in the free area. | `BrowserMobileLoadErrorView.swift` 84-97 | `ui/shell/PageStage.kt`, `ui/shell/LoadErrorView.kt` | gallery: a table fold, a camera at the side | done |
| LA-06 | On a foldable with a side inset the Space strip becomes a vertical rail 80 pt wide from y 226. Android has no clock column, so the window decides: at least 600 dp both ways and a sheet at least 480 dp wide. The rail is 92 dp wide and starts 16 dp under the title, so the lifted lens stays whole. Spaces that do not fit go under More. | `BrowserMobileTabsViewController.swift` 810-832 | `spaces/SpacesLayout.kt`, `spaces/StripPlaces.kt`, `spaces/SpaceStrip.kt`, `ui/kit/Window.kt` | unit test; apksim, gallery: FoldI, Tri2, Tri3, tablets, RTL, font 2; fold, unfold, rotate and resize keep the Space and the scroll | done |
| LA-07 | Holding the vertical rail for 200 ms widens it from 48 pt to 75 to 79 pt and shows the names. The held lens is 68 to 76 dp long, not 92: without refraction a longer one hides the neighbors. | `BrowserMobileSpaceBar.swift` 155-162, 260-267 | `spaces/SpaceStrip.kt`, `spaces/StripPlaces.kt` | apksim, gallery: FoldI, TabL, font 2; the 200 ms not measured | done |
| LA-08 | On a foldable the Spaces sheet has a separate Spaces button with the Space menu beside Close. Android shows it with the rail. | `BrowserMobileTabsViewController.swift` 879-884 | `spaces/SpacesScreen.kt`, `spaces/SpaceMenus.kt` | apksim, gallery | done |

## Stored preferences and files

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| SD-01 | Tab pictures: memory holds up to 96 MB; `Caches/TabThumbnails/{tab id}.jpg` at quality 0.7 keeps them after a relaunch. A closed tab's picture is deleted. On Android memory takes a fortieth of the device's, 24 to 96 MB, and the folder holds up to 64 MB. | `BrowserMobileTabThumbnails.swift` 15-28, 50-68 | `ui/switcher/Thumbnails.kt` | apksim, unit test | done |
| SD-02 | Site icons live in `Caches/Favicons/{host}.png`. | `BrowserMobileFavicons.swift` 29-34, 189-209 | `ui/switcher/Favicons.kt` | apksim | done |
| SD-03 | `BrowserMobileSettings.searchEngine`: engine id, default `google`. | `BrowserMobilePhoneSettingsViewController.swift` 10-18 | `Settings.kt` | — | partial |
| SD-04 | `BrowserMobileSettings.autoOpenKeyboard`: default true. | `BrowserMobilePhoneSettingsViewController.swift` 25-33 | `Settings.kt` | — | partial |
| SD-05 | `BrowserMobileSettings.alwaysSystemPlayer`: default false. | `BrowserMobilePhoneSettingsViewController.swift` 43-52 | `Settings.kt` | — | partial |
| SD-06 | `BrowserMobileSettings.opensAppLinksInApps`: default true. | `BrowserMobilePhoneSettingsViewController.swift` 68-76 | `Settings.kt` | — | partial |
| SD-07 | `BrowserMobileSettings.tabLayout`: `cards` or `grid`. | `BrowserMobileTabLayout.swift` 30, 47-54 | `Settings.kt` | apksim | done |
| SD-08 | `BrowserMobileSettings.moveRecentToEnd`: unset follows the layout. | `BrowserMobileTabLayout.swift` 26, 39-41 | `Settings.kt` | — | partial |
| SD-09 | `BrowserMobileSettings.fullWidth`: default false. | `BrowserMobileTabLayout.swift` 27 | `Settings.kt` | — | partial |
| SD-10 | `BrowserMobileSettings.desktopUnfolded`: default false. | `BrowserMobileTabLayout.swift` 28 | `Settings.kt` | — | partial |
| SD-11 | `BrowserMobileSettings.aiSearch`: provider id, default `googleAI`. | `BrowserMobileSearchProvider.swift` 10, 43-49 | `Settings.kt` | — | partial |
| SD-12 | `BrowserMobileSettings.askAIFirst`: default false. | `BrowserMobileSearchProvider.swift` 8 | `Settings.kt` | — | partial |
| SD-13 | `BrowserMobileSettings.siteSearchDisabled`, default false. | `BrowserMobileSiteSearch.swift` 6-84 | `SiteSearches.kt` | unit test | partial |
| SD-14 | `BrowserMobileSettings.hiddenSites`: shortcuts of the hidden built-in sites. | `BrowserMobileSiteSearch.swift` 6-84 | `SiteSearches.kt` | — | partial |
| SD-15 | `BrowserMobileSettings.customSiteSearches`: the custom sites. | `BrowserMobileSiteSearch.swift` 6-84 | `SiteSearches.kt` | unit test | partial |
| SD-16 | `BrowserMobileRemovedSuggestions`: the last 500 removed suggestion pages. | `BrowserMobileSearchSuggestions.swift` 118-131 | `SearchSuggestions.kt` | unit test | partial |
| SD-17 | `BrowserMobilePagePanel.displayOptionsExpanded`: default false. | `BrowserMobilePagePanel.swift` 50, 589-608 | `ui/search/PagePanel.kt` | apksim | done |
| SD-18 | `browser.mobile.onboardingDone`: default false. | `BrowserMobileOnboardingViewController.swift` 10 | `ui/onboarding/Onboarding.kt` | apksim | done |
| SD-19 | `BrowserMobileTips.shown`: number of tips shown. | `BrowserMobileTips.swift` 30, 68-74 | `ui/tips/Tips.kt` | — | partial |
| SD-20 | `browser.review.days`, `browser.review.lastDay`, `browser.review.version`, `browser.review.lastRequest`: the rating budget. | `BrowserMobileReview.swift` 23-45 | `data/system/ReviewRules.kt` | unit test | done |
| SD-21 | `browser.settings.appLanguage`: language code, unset for System. | `BrowserAppLanguage.swift` 76-88 | `Settings.kt` | unit test | done |
| SD-22 | `browser.settings.voiceSearchLanguages` and `browser.settings.voiceSearchLanguage`: the added languages and the checked one. | `BrowserMobileLanguagesViewController.swift` 10-44 | `Settings.kt` | apksim gallery | done |
| SD-23 | `BrowserMobileSettings.translationTarget`, `BrowserMobileSettings.excludedLanguages`, `BrowserMobileSettings.allowedLanguages`. | `BrowserMobilePageTranslator.swift` 57-92 | `PageTranslator.kt` | unit test | done |
| SD-24 | `browser.settings.contentBlocking`: JSON of the blocker's settings and exceptions. | `BrowserMobileContentBlocking.swift` 8-32 | `Privacy.kt`, `ListFiles.kt` | unit test | done |
| SD-25 | `BrowserMobileSettings.filter.{name}` for annoyances, mobileAds, tracking, banners, dns, badware, scams, gambling, extra, adult: default false. | `BrowserMobilePrivacy.swift` 7-10, 45 | `Privacy.kt`, `ListFiles.kt` | unit test | done |
| SD-26 | `BrowserMobileSettings.blockPopups` and `BrowserMobileSettings.httpsOnly`: default true. | `BrowserMobilePrivacy.swift` 54-55, 70-73 | `Settings.kt` | unit test | done |
| SD-27 | `openarc.mobile.2.{filter}` and `.count`: when an extra list was downloaded and its number of parts. The adult hosts live in `Caches/openarc-private-domains.txt`. | `BrowserMobilePrivacy.swift` 65-68, 155, 173, 224-226 | `Privacy.kt`, `ListFiles.kt` | unit test | done |
| SD-28 | `BrowserMobileSiteSettings.keepsBarExpanded`: hosts whose bar stays up. | `BrowserMobileSiteSettingsViewController.swift` 9-21 | `SiteChoices.kt` | unit test | done |
| SD-29 | `browser.adaptiveDarkMode.enabled` (default false) and `browser.adaptiveDarkMode.excludedHosts`. | `BrowserSiteDarkMode.swift` 20-21, 51-55 | `SiteChoices.kt` | unit test | done |
| SD-30 | `mobile.sync.serverURL`: the chosen sync server. | `BrowserMobileSyncSession.swift` 15, 163 | `data/account/AccountStore.kt` | unit test | done |
| SD-31 | `downloads.json` in the downloads folder: finished downloads, at most 8 MB. | `BrowserMobileDownloadDisk.swift` 43, 53, 226-230 | `data/downloads/Downloads.kt`, in the app's files, with no limit | unit test | done |
| SD-32 | `mobile.scene.<window>.tab`, `.space`, `.recent`, `.switcher`: what each window shows and its orders. | `BrowserMobileWorkspace.swift` 52-57, 199, 891-895, 916-919, 1050-1055 | `WindowMemory.kt` | unit test | partial |
| SD-33 | `MobileProfile/` in the app's private storage: the SQLite database of tabs, Spaces, archive and the sync queue, and the Downloads folder. | `BrowserMobileProfileRegistry.swift` 106-122 | `ProfileDocument.kt` | unit test | partial |
| SD-34 | `MobileTabDevice`: this device's id in the synced tab list, left out of backups. | `BrowserMobileProfileDocument.swift` 9-33 | `ProfileDocument.kt` | — | partial |
| SD-35 | Auto-Archive on or off and its time live in the profile database: off, 30 days by default. | `BrowserMobileProfileDocument.swift` 191-223 | `ProfileDocument.kt` | unit test | partial |
| SD-36 | `Chats/<id>.json`: the turns of a chat. Encrypted at rest and left out of backups. | `BrowserMobileChatThread.swift` 16-45 | `data/ai/ChatThread.kt` (`noBackupFilesDir/chats`) | unit test | partial |
| SD-37 | `BrowserMobileSettings.useChatGPTForSummaries`: ChatGPT for summaries, off by default. | `BrowserMobileSummaries.swift` 32, 65, 122 | `data/ai/AiServices.kt` (`BrowserMobileSettings.summaryProvider`) | apksim, gallery | done |
| SD-38 | `BrowserMobileSettings.summaryDeviceID`: the device's id for ChatGPT sign-in. | `BrowserMobileSummaryViewController.swift` 137-139 | `data/ai/ChatGptAccount.kt` (in the Keystore-sealed store) | unit test | partial |
| SD-39 | Keychain "OpenArc Summaries": the ChatGPT tokens (this device only) and registration (synced). Android: the Keystore. | `BrowserMobileSummaries.swift` 69-83, 125-145 | `data/ai/SecretStore.kt` | unit test | partial |
| SD-40 | `BrowserMobileExtensions.controllerIdentifier`: ties extension storage to the app across launches. | `BrowserMobileExtensions.swift` 26-40; `BrowserWebExtensionLibrary.swift` 202-211 | — | — | todo |
| SD-41 | `WebExtensions/`: unpacked extensions and the list of installed ones. | `BrowserMobileExtensions.swift` 26-40; `BrowserWebExtensionLibrary.swift` 215-220 | `ChromiumExtensions.kt`: `Unpacked Extensions/` holds those from a .zip, Chromium's profile the rest | —; compiled only | partial |

## Errors

| ID | Feature | iOS source | Android source | Checked | Status |
| --- | --- | --- | --- | --- | --- |
| ER-01 | Session cannot be read or saved: "Opening your tabs" or "Changes could not be saved" with the error text and a Retry button that repeats the write. | `BrowserMobilePhoneViewController.swift` 1048-1052, 1100-1115 | `ui/shell/BrowserWindow.kt`, `ui/shell/LoadErrorView.kt` | —; a failed write shows a toast with Retry | partial |
| ER-02 | A page that failed to load shows the load error view in the page's place, centered between the status bar and the bar. Reload is in the page menu. | `BrowserMobilePhoneViewController.swift` 799-803, 1083-1085 | `ui/shell/LoadErrorView.kt` | apksim | done |
| ER-03 | A navigation error with no page shows "Page could not load", the error and Try Again. | `BrowserMobilePhoneViewController.swift` 1104-1117 | — | — | todo |
| ER-04 | Load error view: a drawn face with crossed eyes, "Loading Error" 28 pt semibold and the error text 20 pt, light and dark colors. Text scales with the system size. | `BrowserMobileLoadErrorView.swift` 13-39, 57-80, 128-136 | `ui/shell/LoadErrorView.kt` | apksim | done |
| ER-05 | "Couldn't save site search" alert when saving or removing a custom site fails. | `BrowserMobileSiteSearchViewController.swift` 184-192 | — | — | n/a: the sites are saved in the app's own settings, which do not refuse |
| ER-06 | A list that failed shows "Update failed. Toggle to retry." Only an HTTPS answer of 200 with 1 KB to 16 MB of text counts; the wait is 40 s. | `BrowserMobilePrivacySettings.swift` 119-122; `BrowserMobilePrivacy.swift` 188-230 | — | — | todo |
| ER-07 | Archive could not load: "The archive could not be loaded. Try again." with Retry. | `BrowserMobileArchiveViewController.swift` 421-428, 493-497 | — | — | todo |
| ER-08 | Archive search too long: "Use a shorter search." with no Retry. | `BrowserMobileArchiveViewController.swift` 424-427 | — | — | todo |
| ER-09 | Archive could not change: "The archive could not be changed. Try again." Retry repeats the same delete, clear or Auto-Archive choice. | `BrowserMobileArchiveViewController.swift` 473-477, 657-687 | — | — | todo |
| ER-10 | Sign-in from a hidden window: "Open this window to sign in." A second one: "Sign-in is already in progress." | `BrowserMobileAppleSignInService.swift` 102-124 | — | — | todo |
| ER-11 | With no server: "Sign out before changing the server." and "Enter an HTTPS server address without a path." for a wrong one. | `BrowserMobileSyncSession.swift` 305-317 | — | — | todo |
| ER-12 | A failed transfer says "The download failed."; no place to write says "Couldn’t save this download." | `BrowserMobileDownloads.swift` 408-441 | — | — | todo |
| ER-13 | Failed loading, clearing, deleting or saving of the list shows its own message above the list and Retry, which repeats what failed. | `BrowserMobileDownloads.swift` 162-165, 286-313, 609-624 | — | — | todo |
| ER-14 | Clearing while a copy is saved: "Finish any Save to Files actions or retry pending deletions, then try Clear Completed again." | `BrowserMobileDownloadsViewController.swift` 299-316 | — | — | todo |
| ER-15 | Saving a copy fails: "This file could not be prepared. Try Save to Files again." | `BrowserMobileDownloadsViewController.swift` 536-544 | — | — | todo |
| ER-16 | A page whose process died reloads by itself when it is in front. A second death within 15 s shows "The page stopped responding. Tap Reload to try again." | `BrowserWebKitEngine.swift` 219, 1935-1992 | — | — | todo |
| ER-17 | A failed load shows the engine's own text. A cancelled load and a jump to another app show nothing. | `BrowserWebKitEngine.swift` 1608-1630 | `WebPage.kt`, `ui/shell/LoadErrorView.kt` | apksim | done |
| ER-18 | A main-frame address of a kind no app can open: "This link requires an unsupported app or browser page. Open another web address." | `BrowserWebKitEngine.swift` 1754-1775 | — | — | todo |
| ER-19 | A typed address that is neither http nor https: "This address cannot be opened in this browser. Use an HTTP or HTTPS address." | `BrowserMobileWorkspace.swift` 504-535, 570-578 | `BrowserWorkspace.kt` | unit test | partial |
| ER-20 | A synced tab whose address does not work here: "This address is unavailable on this device." | `BrowserMobileWorkspace.swift` 391-399, 976-981 | `BrowserWorkspace.kt` | unit test | partial |
| ER-21 | Unsaved changes: "Changes could not be saved. Retry before closing the browser." If retrying cannot help: "Keep this window open to preserve your unsaved work." | `BrowserMobileWorkspace.swift` 1091-1098 | `BrowserWorkspace.kt` | — | partial |
| ER-22 | "This archived tab is no longer available." when another window or device took it. | `BrowserMobileProfileDocument.swift` 161-182 | `ProfileDocument.kt` | unit test | partial |
| ER-23 | Auto-Archive could not save, load or check: its own message with "Try again." | `BrowserMobileProfileDocument.swift` 204, 220, 291 | `ProfileDocument.kt` | — | partial |
| ER-24 | "Tabs could not be saved. Try again." when a tab cannot be written; the tab does not open. On Android it opens in memory and is written with Retry. | `BrowserMobileProfileDocument.swift` 693-697, 742-754 | `ProfileDocument.kt`, `BrowserWorkspace.kt` | — | partial |
| ER-25 | A saved session that cannot be read stays on disk untouched and the window shows why. | `BrowserMobileSession.swift` 48-68; `BrowserMobileFileSessionStore.swift` 28-48 | `BrowserWorkspace.kt` | unit test | partial |
| ER-26 | Dictation with Whisper fails: "OpenAI didn't accept the key" or "Whisper couldn't hear that". | `BrowserMobileDictation.swift` 66-74 | `ui/ai/DictationButton.kt`, `ui/ai/VoiceAssistantView.kt` | — | partial |
| ER-27 | Dictation with no permission stops without a message. | `BrowserMobileDictation.swift` 121-130, 198-205 | `ui/ai/Microphone.kt` (silent the first time; once Android no longer asks, an alert opens its settings) | apksim, gallery | done |
| ER-28 | Summary with nothing to read: "No readable text on this page." | `BrowserMobileSummaryViewController.swift` 337-340 | `ui/ai/AiProblem.kt`, `ui/ai/SummaryScreen.kt` | apksim, gallery | done |
| ER-29 | Summary with no provider: "Enable Apple Intelligence in Settings or choose ChatGPT in Page Summaries.", in a private tab "Private summaries require Apple Intelligence." Android names its own model. | `BrowserMobileSummaryViewController.swift` 347-352 | `ui/ai/AiProblem.kt`, `ui/ai/SummaryScreen.kt` | apksim, the app; the private tab in the gallery | done |
| ER-30 | Summary failed on the device: "Couldn’t summarize this page. Check your summary settings." | `BrowserMobileSummaryViewController.swift` 368-374 | `ui/ai/AiProblem.kt`, `ui/ai/SummaryScreen.kt` | apksim, gallery | done |
| ER-31 | ChatGPT failed: "ChatGPT · HTTP 429 · …" or the network's own text. In a chat it shows under the answer with Retry. | `BrowserMobileSummaries.swift` 16-22; `BrowserMobileChatViewController.swift` 263-264, 279-287 | `ui/ai/AiProblem.kt`, `ui/ai/ChatCells.kt` (plain words for each reason, with the next step) | apksim, gallery | done |
| ER-32 | "Couldn’t update ChatGPT sign-in" alert when signing in or out fails. | `BrowserMobileSummaryViewController.swift` 99-100, 125-133, 163-165 | `ui/ai/AiSetup.kt`, `ui/ai/AiProvidersScreen.kt` | — | partial |
| ER-33 | "Extension Not Added" with the reason when the download or package is bad. | `BrowserMobileExtensions.swift` 152-155 | — | — | todo |

## Replacements

| iOS | Android | What people notice |
| --- | --- | --- |
| WebKit (WKWebView) | OpenArc's own Chromium | Pages render as in Chrome. Site permissions are remembered by the engine and need a place to reset them. |
| UIKit views | Android Views built in Kotlin | Nothing. |
| Liquid Glass and system blur | OpenArc's own glass: blur where the device can, a tinted fill elsewhere | Glass is flatter on older devices. |
| Left edge swipe closes a tab | System Back with predictive back: history first, then what is open, then the tab. The closing gesture itself moves off the edge | Both edges belong to the system. Tip 5 and the tour card say how to close a tab here. |
| Right edge swipe brings a closed tab back | A gesture or button away from the edge | The same action from another place. |
| Engine edge swipes for back and forward | System Back; Forward in the page menu | No forward swipe from the edge. |
| Keyboard layout guide and notifications | `WindowInsetsAnimation` and its controller | The search panel follows the keyboard the same way. |
| Safe area, camera column | `WindowInsets`, display cutouts, hinge from androidx.window | Layout follows the window, not the model. |
| Apple Intelligence | Gemini Nano through ML Kit GenAI | Fewer devices and languages have it. Without it summaries need ChatGPT and voice questions go to search. |
| Translation framework | ML Kit translation | Other language pairs and quality; models download on first use. |
| Speech framework | `SpeechRecognizer`, on the device when it can | Languages depend on the recognizer the device has. |
| AVSpeechSynthesizer | `TextToSpeech` | Other voices. |
| System link and image menus | OpenArc's own menus over the engine's long press | Same items, own look. |
| Web page's file, camera and photo sheet | Photo picker, system file picker, camera intent | System screens instead of a small menu. |
| The system video player | OpenArc's full screen for the engine's video, picture-in-picture by the system | Controls differ. |
| WidgetKit | `AppWidgetProvider` with `RemoteViews` | Same two sizes; the launcher decides the grid. |
| Home Screen quick actions | App shortcuts | Can also be pinned as icons. |
| Alternate app icons | Launcher aliases | The launcher may take a moment or move the icon. |
| Default browser page in Settings | `ROLE_BROWSER` request | One dialog instead of a trip to Settings. |
| Universal links and `UIApplication.open` | App Links and intents, `intent:` addresses included | The question names the app the intent opens. |
| Sign in with Apple sheet | Apple's web sign-in through the server | A web page in place of the system sheet. |
| ASWebAuthenticationSession, SFSafariViewController | An auth tab or Custom Tab | Opens in the default browser's sheet, which can be OpenArc. |
| Keychain | Keystore-encrypted storage | Nothing. |
| iCloud Keychain sync (OpenAI key, ChatGPT registration, custom site searches) | None on the device; use OpenArc's account sync or ask again | Keys are entered once per device. |
| App Store review prompt | Play In-App Review | Play decides if it shows. |
| Save to Files | `ACTION_CREATE_DOCUMENT` | System file picker. |
| Photo library, add only | MediaStore | No permission question. |
| Share sheet | `ACTION_SEND` chooser | System look. |
| App language through bundles | Per-app languages (`LocaleManager`) | Also changes in the system's settings; layout direction follows at once. |
| UIScene windows | Activities in multi-window | New window from the launcher or a tab's menu. |
| SF Symbols, Space icons included | Vector icons and a map from symbol names | A symbol with no pair shows a plain one. |
| UIFeedbackGenerator | `HapticFeedbackConstants` | Strength depends on the device. |
| VoiceOver | TalkBack with custom actions | Same labels and actions. |
| Reduce Motion | Animator duration scale of 0 (Remove animations) | Same. |
| Reduce Transparency | No system setting; follows the high contrast text setting | Glass turns solid with it. |
| Dynamic Type | Font scale | Same. |
| Data protection and backup exclusion | File-based encryption and data extraction rules | Nothing. |
| WKWebExtension | Extension support in OpenArc's Chromium | Chrome Web Store extensions; Firefox add-ons only where they are Chrome-compatible. |
| iOS user agent | Chrome on Android user agent | Sites send their Android pages. |

## Not applicable

| iOS | Why |
| --- | --- |
| Screen Time cover over a page | Digital Wellbeing pauses whole apps; there is nothing to embed. |
| Tinted and clear Home Screen icon looks (`AppIcon*.icon`) | Android has one monochrome layer for themed icons. |
| `PrivacyInfo.xcprivacy` | The Data safety form in Play Console replaces it. |
| `NSAppTransportSecurity` exception | Cleartext is set in the network security config. |
| Web browser and Sign in with Apple entitlements | Android has a role and a web sign-in; neither needs an entitlement. |
| Privacy usage texts in `Info.plist` | Android's permission dialogs take no text of the app. Say why before asking. |
| Import of the old single-window session files ("Imported Window N") | No Android version ever wrote them. |
| Sync identity import from the first iOS profile format | The same reason. |
| Availability checks for iOS 18.4 and 26 | Android checks API levels and model availability instead. |
