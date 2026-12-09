# Page tools

Tools that work on the page in front: Reader, Summarize, Adaptive Dark Mode, the video viewer, highlights, Hide Distracting Items, Notify Me and Describe a Boost. Each one is a command (`BrowserCommandID`), so it is in the command bar, the menus, Settings ▸ Shortcuts and the toolbar palette. Reader, Dark Mode for This Site, Summarize and Notify Me also have a tile in the site control center, lit while on; Hide Distracting Items is the Boost editor's Zap there. Incognito windows keep no highlights, dark mode exceptions or watches.

## Code

| Piece | Where |
| --- | --- |
| Commands, availability and actions | `BrowserChromeModel+PageTools.swift` |
| The page side: Reader, the Aa panel, the summary card, the video viewer, highlights, dark mode without the engine | `Resources/OpenArcPageTools.js` |
| Reader settings, the poll the page answers, the summary prompt, search results pages | `BrowserPageTools.swift` |
| Notify Me: watches, their schedule, the checker and its notifications | `BrowserPageWatches.swift`, `NativeUI/BrowserPageWatchSheet.swift` |
| Describe a Boost | `Intelligence/BrowserBoostWriter.swift`, `NativeUI/BrowserBoostDescriptionSheet.swift` |
| Strings | `BrowserStrings+PageTools.swift` |

`OpenArcPageTools.js` installs `window.__openArcMacTools` once per page. Its overlays live in a shadow root styled with constructable stylesheets (`adoptedStyleSheets`), so a page's Content Security Policy cannot block them, and build their DOM without `innerHTML`, so Trusted Types pages accept them. Its classes start with `oa-` to stay clear of the article's own. The app polls the page while Reader or the video viewer is open (`BrowserPageToolsPoll`) to learn about closes, Aa changes and a click on Summarize.

## Tools

- **Reader** (⌃⌘R) parses the page with Readability and shows the article over it. The Aa panel sets the theme (light, sepia, gray, dark), the typeface and the size, kept for every site in `browser.reader.settings`. With Apple Intelligence, Reader's Summarize button streams a summary into the article's head.
- **Summarize Page** opens Reader and streams a three or four sentence summary of the article into its head (`BrowserPageSummary`). A page behind a paywall often still carries the whole article for search engines, in its JSON-LD `articleBody` or a hidden `itemprop="articleBody"`; when that text is clearly longer than what Readability finds, the summary reads it (`readerText` in `OpenArcPageTools.js`). Get Text of Page for Siri and Shortcuts reads the same text.
- **Adaptive Dark Mode** (Settings ▸ General, off at first) turns websites dark while OpenArc's appearance is dark, and back when it turns light (`BrowserSiteDarkMode`). **Dark Mode for This Site**, the moon in the site control center, turns it on when it is off, and otherwise turns it off or back on for the site, kept per host; incognito windows cannot change a site's exception. CEF pages get `prefers-color-scheme: dark` and the engine's automatic dark mode through DevTools (`Emulation.setEmulatedMedia`, `Emulation.setAutoDarkModeOverride`). Chromium keeps that emulation per renderer, so the page's DevTools session also auto-attaches to each cross-site frame as it starts (`Target.setAutoAttach`, flattened, without waiting for the debugger: under CEF such frames never finished loading) and sets the same emulation there as the frame commits, as a sign-in frame from another site would otherwise stay light; WebKit and Ladybird pages get an inverting stylesheet that leaves pictures and video alone, unless the page is dark already. A page that loads gets it again.
- **Video Viewer** puts the page's playing video, or else its largest one, in a dimmed overlay with its own controls; Escape or a click outside closes it.
- **Highlight Selection** (⌃⌘H) marks the selected text, keeps it per page without the fragment (`BrowserPageHighlights`) and adds it to the page's note with a link to the text. The marks come back on the next visit.
- **Hide Distracting Items** starts zapping for the site's Boost: hovered elements outline and a click hides them, stored as the Boost's zapped selectors.
- **Notify Me** asks what to wait for on the page ("the price drops below $60") and how often to look: hourly, every six hours or daily at a time. While OpenArc runs, `BrowserPageWatchChecker` fetches the page without cookies when it is due, keeps its readable text, and asks Apple Intelligence whether the wait is over compared with the last text. Without Apple Intelligence any change of the text is reported. A click on the notification opens the page.
- **New Boost from Description** shows kinds of Boosts with example requests and a field. Apple Intelligence writes the name, CSS and JavaScript from the request and an outline of the page (`BrowserBoostWriter.pageOutlineScript`); the Boost is saved for the site and its editor opens. The instructions carry examples and ask for CSS unless behavior is needed (`needsJavaScript`).

## Around the tools

- **Back to Search Results** (⌥⌘S) goes back in the tab's history to the latest results page of a search engine from Settings ▸ Search (`BrowserSearchEngine.searchedText`).
- **Recently Closed** in the Archive menu lists the latest closed tabs; a long press on New Tab in the sidebar shows the same list.
- **Instant answers** in the command bar: sums and unit conversions at once from the core (`instant_answers.rs`, [rust-core.md](rust-core.md)); currency (open.er-api.com), weather (Open-Meteo), flights (adsbdb) and encyclopedia lookups (Wikipedia, with its picture) once typing pauses. A click copies a result or opens its page.
- **The command bar's magnifier** opens a menu with the search engines and the latest searches. Command-Down and Command-Up jump between the groups of rows.
- **Dragging the address** out of the address row gives the page's link with its title (`BrowserPageLinkDrag`).
- **Tabs from iPhone and iPad** opens the Library at the mobile tabs ([sync-mobile-tabs.md](sync-mobile-tabs.md)).

## Other devices and Siri

- **Handoff.** The key window offers its shown page as an `NSUserActivityTypeBrowsingWeb` activity (`BrowserHandoff`), so the person's iPhone or iPad can continue it. Incognito windows and pages that are not on the web offer nothing. A page handed over from another device opens in a new tab (`application(_:continue:restorationHandler:)`; `NSUserActivityTypes` in `OpenArc-Info.plist`).
- **Siri and Shortcuts** (`BrowserAppIntents.swift`). `BrowserPageEntity` is an open page: Shortcuts can ask for the shown page, a page's text, or open an address, and the key window's activity names its page entity, so Siri can read the page on screen as text. The app target builds App Intents metadata (`ENABLE_APP_INTENTS_METADATA_GENERATION` and `LM_ENABLE_LINK_GENERATION` in `project.yml`; other targets keep both off).

## Checking

Unit tests: `Tests/OpenArcTests/BrowserPageToolsTests.swift` and `BrowserInstantAnswerTests.swift`. Live checks run in an isolated copy as `script/cef_smoke_test.sh` does, driven with `openarc command <id>` (`toggleReader`, `summarizePage`, `toggleSiteDarkMode`, `watchPage`, `describeBoost`, …) and cua-driver in the background. Apple Intelligence features need it on in the Mac's System Settings.
