# Max

Max is OpenArc's set of on-device Apple Intelligence features (Foundation Models, macOS 26). Each request runs in its own `LanguageModelSession` on the Mac; page text, tab titles, and file names never leave the device. Instant Links and 5-Second Previews fetch public pages and search results without the user's cookies (`BrowserLinkFetch`, an ephemeral `URLSession`).

All features are off by default in Settings › Max. "Automatically turn on future Max features" enables features added in later versions (`BrowserMaxSettings.addingNewFeatures`). Features run only when Apple Intelligence is available (`BrowserIntelligence.availability`); otherwise Settings explains why and links to System Settings when it is turned off. Incognito windows run no Max features.

## Code

| Piece | Where |
| --- | --- |
| Settings and their storage (`browser.settings.max`) | `Intelligence/BrowserMaxFeature.swift`, `BrowserUserPreferencesStore.maxSettings` |
| The model: availability, typed answers, streamed text | `Intelligence/BrowserIntelligence.swift` |
| Prompts and `@Generable` answers | `Intelligence/BrowserMaxTasks.swift` |
| Page reading, trimming and checking what the model wrote | `Intelligence/BrowserMaxText.swift` |
| A window's feature state and actions | `Intelligence/BrowserMaxCoordinator.swift` (`BrowserChromeModel.maxFeatures`) |
| Today groups | `BrowserChromeModel+TodayGroups.swift`, `Sidebar/BrowserSidebarTodayGroupHeader.swift` |
| Cards over the window | `NativeUI/BrowserMaxOverlays.swift`, `BrowserDownloadRenameCard`, `BrowserLinkPreviewCard` |
| Settings pane | `NativeUI/BrowserMaxSettingsViewController.swift`, `NativeUI/BrowserMaxFeaturePicture.swift` |

The model's context window is 4,096 tokens, so `BrowserMaxText.trimmed` cuts page text to about 4,500 characters. When a page has enough prose, `readableText` keeps its headings and paragraphs and drops menus and language lists.

## Features

- **Tidy Tabs.** With six or more Today tabs, hovering the sidebar shows Tidy beside Clear on the divider; Tidy Today Tabs in the command bar does the same. While the model runs, the divider animates as a wave. Tabs sharing a topic group under a heading below ungrouped tabs in one Undo step. Groups are stored per profile in user defaults by tab sync ID (`browser.max.todayGroups.<profile>`). A tab leaves its group when moved out of Today or closed, and empty groups are removed. A group heading's menu has Ungroup and Archive Tabs in Group. Groups are local; sync carries only tab order.
- **Instant Links.** Shift-Return on a search in the command bar immediately opens a blank tab at the top of Today. The model converts the query into one or more searches and a result count; each search fetches DuckDuckGo HTML results, and the tab loads the first result. Additional results open as tabs below it, or beside it in a Split View when requested. If no results are found, the tab loads the search itself.
- **5-Second Previews.** Holding Shift on a link for 0.3 s—or hovering for 0.5 s on Google results, DuckDuckGo, Bing, and Hacker News—shows a card by the pointer with the site, page title, main point, and up to four facts. Clicking opens the page in a new tab; Escape, clicking elsewhere, scrolling, or typing closes the card. Summaries are cached for the last 40 links.
- **Ask on Page.** In Find, text that reads as a question (three words or a question mark) offers "Ask about this page". ⌘-Return—or Return when the page has no match—reads the page text and streams the answer under Find.
- **Tidy Tab Titles.** Moving a tab from Today to pinned tabs or Favorites gives it a shorter title as an undoable rename, unless it already has one. The row sweeps once and shows "Double-click to rename" for 3 s. Restores and synced changes are left alone.
- **Tidy Downloads.** A finished download is renamed on disk to a clearer name, keeping its extension; collisions append " (1)". A card above the sidebar footer shows the new name and the struck-through old name for 8 s (extended while hovered), with Undo and Close.
- **Answers in the Command Bar.** Typed text that is not an address offers "Ask Apple Intelligence" second in the list. Selecting it streams the answer into the bar in place of suggestions; typing again restores suggestions.

## Checking

Unit tests: `Tests/OpenArcTests/BrowserMaxTests.swift`. Live checks need Apple Intelligence on: run an isolated copy as `script/cef_smoke_test.sh` does, set `browser.settings.max` in its defaults domain, and drive it with the agent CLI (`openarc commandbar`, `openarc command tidyTodayTabs`, `openarc hover`) and cua-driver.
