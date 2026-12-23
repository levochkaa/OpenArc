# Android window matrix

Checked 2026-12-23 on the WebView build in `apksim`: Android 17 (API 37), sizes from `Android/profiles`.

**Legend.** A: passed in the app. G: passed in the gallery. F: failed, fixed and passed again. X: fails. Empty: not checked yet.
n1: one size stands for all. n2: not run. n3: the page draws it. n4: the gallery has no page, `apksim` no hinge or camera.
n5: voice, the extensions list not run. E10 and E17: Chromium build on the emulator, Android 10 and 17.

## By window

Light, font scale 1, English. P360 360x780 dp, P412 412x915, Land 915x412, Flip 412x1006, Cover 360x390, FoldO 368x905, FoldI 707x823,
Tri1 403x893, Tri2 819x893, Tri3 1274x893, TabP 800x1280, TabL 1280x800, Top 412x450, Side 320x800, Win 500x600.

| Scenario | P360 | P412 | Land | Flip | Cover | FoldO | FoldI | Tri1 | Tri2 | Tri3 | TabP | TabL | Top | Side | Win | E10 | E17 | Fixed |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Welcome | A G | A G | A F | A G | A F | A G | A G | A G | A G | A G | A G | A G | A G | A G | A G | A | A | cut text on a low window |
| Start, restore the tab | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A F | A F | closing one of two windows ended the app |
| Load a page, scroll, keep the place | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A |  |
| Load error, blank tab, home | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A | A |  |
| Bar: swipe to a tab, lift to search | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A | A |  |
| Bar: comes back by a pull at the page's top | n1 | A F | n1 | n1 | n1 | n1 | n1 | n1 | n1 | n1 | n1 | n1 | n1 | n1 | n1 | A | A | stayed down after Find |
| Search with the keyboard | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A | A | Ctrl+L, Escape; kept beside a fold |
| Page menu | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A | A | Escape; kept beside a fold |
| Find on Page | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A | A | Ctrl+F, Escape |
| Full screen | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | Escape went to the page; video was black on Chromium |
| Page's alert and prompt | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A F | A | A | keys and focus stay in the question; two answers share a line only where both fit |
| Tabs: cards | A G | A G | A G | A G | A G | A G | A G | A G | G | G | G | G | A G | A G | A G | A | A |  |
| Tabs: grid | G | G | G | G | G | G | G F | G | A G | A G | A G | A G | G | G | G | n2 | n2 | a side camera narrowed a wide window |
| Spaces | G | G | G | G | G | G | G F | G | G F | G F | G F | G F | G | G | G | A | A | sheet order for TalkBack; a rail of Spaces on a phone that unfolds like a passport |
| Archive | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A | A | date and Restore Tab spoken |
| Account | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A F | n2 | buttons lost their color on a resize; the keyboard hid the address |
| Settings | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A | A | title before the value |
| Settings: subpages, licenses | G | G | G | G | G | G | G F | G | G F | G F | G F | G F | G | G | G | A | A | a short sheet is a short card; an unsaved key says why |
| Chat, HTML answer | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | n2 | n2 |  |
| Summary | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A F | A F | OpenAI's sign-in opened under it |
| Voice | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | n2 | A | kept beside a fold |
| Downloads list, toast, question | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A | A | colors in a new theme; Delete for TalkBack |
| Extensions, their menus and store | G | G | G | G | G | G | G | G | G | G | G | G | G | G | G | A | A |  |
| Tips | G | G F | G | G | G | G | G | G | G | G | G | G | G | G | G | A | A | covered Add to OpenArc on a store page |

In the app each size was also rotated with Search, Find, the page menu, the tabs, an alert and full screen open.

## By condition

Dark: P412, FoldI. Font 2 and RTL (Arabic): P360, FoldI. Book: FoldI half open. Table: Flip half open. Camera: Land, at the left.
Resize: P412 to Land, FoldI, Top, TabL and back with the screen open. Theme: changed with the screen open. Motion: Reduce Motion, P412, FoldI.
TalkBack: the tree's labels, order and 48 dp targets, P412, FoldI. Hinges and cameras are the gallery's own (`--es fold`, `--es cutout`).
On the emulators with Chromium: Android 17 in light, dark with font 2 and RTL, Arabic, landscape, split screen with two windows, gesture
and three-button navigation; Android 10 in light and dark, font 2 and RTL, gesture and three-button navigation.

| Scenario | Dark | Font 2 | RTL | Book | Table | Camera | Resize | Theme | Motion | TalkBack |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Welcome | G | G | G | G | G | G | G | G | n2 | G |
| Page, error, bar | G | G | G | G | G | G | A G | G | n2 | G |
| Search | G | G | G | G F | G F | G | A G | G | G | G F |
| Page menu | G | G | G | G F | G F | G | A G | G | G | G F |
| Find on Page | G | G | G | G F | G | G | A G | G | n2 | G |
| Full screen | n3 | n3 | n3 | n4 | n4 | n4 | A | n3 | n3 | n3 |
| Alert, prompt, menu | G | G | G F | G F | G F | G F | A G | G | G | G F |
| Tabs: cards, grid | G | G | G | G | G | G F | A G | G | G | G |
| Spaces, archive, account | G | G | G | G F | G F | G F | G F | G | n2 | G F |
| Settings and subpages | G | G F | G | G F | G F | G F | G | G | G | G F |
| Chat, summary, voice | G | G | G | G F | G F | G | G n5 | G | n2 | G |
| Downloads | G | G | G | G F | G F | G F | n2 | G F | n2 | G F |
| Extensions, tips | G | G | G | G F | G F | G | G n5 | G | n2 | G |

Address row, search field and Find buttons are 44 dp, as on iOS.

## Frame times

`apksim` on an M5 Max, P412, milliseconds; a phone is slower. No layout and no picture decoding on the main thread in these frames.

| Motion | UI thread p50 / p95 / max | Frame p50 / p95 |
| --- | --- | --- |
| Tabs grid, 100 tabs, fling | 0.3 / 0.5 / 0.9 | 4.0 / 7.5 |
| Tabs cards, 100 tabs, fling | 0.3 / 0.4 / 0.6 | 4.7 / 7.6 |
| Tabs, open and close | 0.4 / 1.2 / 1.3 | 6–9 / 10; the first run 72–95: shaders compile |
| Page menu | 0.2 / 0.5 / 0.9 | — |
| Search | 0.2 / 0.3 / 2.1 | — |
| Swipe to a tab | 0.2 / 1.0 / 1.7 | — |
| Settings, scroll | 0.3 / 1.1 / 2.1 | — |
| Spaces | 0.2 / 0.9 / 2.0 | — |
| Long chat, scroll | 0.4 / 1.5 / 2.1 | — |
