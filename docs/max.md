# Max

Max is OpenArc's set of on-device Apple Intelligence features (Foundation Models, macOS 26). Each request runs in its own `LanguageModelSession` on the Mac; page text, tab titles, and file names never leave the device. 5-Second Previews fetch the linked page without the user's cookies (`BrowserLinkFetch`, an ephemeral `URLSession`). Instant Links searches in a tab with the search engine chosen in Settings, like a typed search. The GPUI shell on Windows and Linux, and on the Mac when asked, runs the same tasks on the person's ChatGPT plan instead ([below](#the-gpui-shell)).

Before macOS 26 there is no Foundation Models framework. The app still runs there (its deployment target is macOS 13): `BrowserIntelligence.currentAvailability()` answers `notEligible`, so the AppKit interface shows every feature as unavailable, with the note Macs without Apple Intelligence get, and the `@Generable` answer types (`BrowserMaxAnswers`, `BrowserGeneratedBoostAnswer`, `BrowserPageWatchVerdict`) exist only on macOS 26. The GPUI shell runs Max on the ChatGPT plan there, as on Windows and Linux, and Settings › Max has no Model choice (`intelligence::apple_possible`).

All features are off by default in Settings › Max. "Automatically turn on future Max features" enables features added in later versions (`BrowserMaxSettings.addingNewFeatures`). Features run only when Apple Intelligence is available (`BrowserIntelligence.availability`); otherwise Settings explains why and links to System Settings when it is turned off. Incognito windows run no Max features.

## Code

| Piece | Where |
| --- | --- |
| Settings and their storage (`browser.settings.max`) | `Intelligence/BrowserMaxFeature.swift`, `BrowserUserPreferencesStore.maxSettings` |
| The model: availability, typed answers, streamed text | `Intelligence/BrowserIntelligence.swift` |
| Prompts and `@Generable` answers | `Intelligence/BrowserMaxTasks.swift` |
| Page reading, trimming and checking what the model wrote | `Intelligence/BrowserMaxText.swift` |
| A window's feature state and actions | `Intelligence/BrowserMaxCoordinator.swift` (`BrowserChromeModel.maxFeatures`) |
| Today groups and folders | `BrowserChromeModel+TodayGroups.swift`, `Sidebar/BrowserSidebarTodayGroupHeader.swift` |
| Cards over the window | `NativeUI/BrowserMaxOverlays.swift`, `BrowserDownloadRenameCard`, `BrowserLinkPreviewCard` |
| Settings pane | `NativeUI/BrowserMaxSettingsViewController.swift`, `NativeUI/BrowserMaxFeaturePicture.swift` |

The model's context window is 4,096 tokens, so `BrowserMaxText.trimmed` cuts page text to about 4,500 characters. When a page has enough prose, `readableText` keeps its headings and paragraphs and drops menus and language lists.

## Features

- **Tidy Tabs.** With six or more Today tabs, hovering the sidebar shows Tidy beside Clear on the divider; Tidy Today Tabs in the command bar does the same. While the model runs, the divider animates as a wave. Tabs sharing a topic group under a heading below ungrouped tabs in one Undo step; tabs in Today folders are excluded. Groups and folders are stored per profile in user defaults by tab sync ID (`browser.max.todayGroups.<profile>`). A tab leaves its group when moved out of Today or closed, and empty groups are removed. A group heading's menu has Ungroup and Archive Tabs in Group. Groups and folders are local; sync carries only tab order.
- **Folders in Today.** A Today tab's menu has New Folder (the clicked and the shown tab, or the selected ones), Move to Folder, and Remove from Folder. A Today folder is a row with its tabs indented below it. Clicking opens or closes it; a closed folder still shows the tab on screen. Its menu has Rename, Remove Folder (the tabs stay), and Archive Tabs in Folder. A folder's tabs stay together: dropping a tab between two of them adds it, and dragging one away removes it (`BrowserTodayGroupOrder`). Folders are not part of Max and work with it off.
- **Instant Links.** Shift-Return on a search in the command bar immediately opens a blank tab at the top of Today. The model turns the text into one or more searches, a result count, and a layout. Each search loads in its own tab with the search engine from Settings; a script reads the organic results off the page (`BrowserInstantLinksSearch`, one rule per engine, without ads), and the tab goes to the first. Google's `/goto`, Brave's `/go`, and Baidu's `/link` hide the address, so the tab follows them like a click. Additional results open as tabs below it; when requested, the tabs open side by side in a Split View or in a folder in Today. A search with no results stays on its results page.
- **5-Second Previews.** Holding Shift on a link for 0.3 s—or hovering for 0.5 s on Google results, DuckDuckGo, Bing, and Hacker News—shows a card by the pointer with the site, page title, main point, and up to four facts. Clicking opens the page in a new tab; Escape, clicking elsewhere, scrolling, or typing closes the card. Summaries are cached for the last 40 links. A written summary has a share button beside the sparkles: Copy Summary copies the title, the main point, the facts as a list and the link as text (the core's `link_summary_share_text`), and Copy as Image copies the card, without the button, as a PNG at twice its size; the card stays while the menu is open.
- **Ask on Page.** In Find, text that reads as a question (three words or a question mark) offers "Ask about this page". ⌘-Return—or Return when the page has no match—reads the page text and streams the answer under Find.
- **Tidy Tab Titles.** Moving a tab from Today to pinned tabs or Favorites gives it a shorter title as an undoable rename, unless it already has one. The row sweeps once and shows "Double-click to rename" for 3 s. Restores and synced changes are left alone.
- **Tidy Downloads.** A finished download is renamed on disk to a clearer name, keeping its extension; collisions append " (1)". A card above the sidebar footer shows the new name and the struck-through old name for 8 s (extended while hovered), with Undo and Close.

- **Page tools.** Summarize Page, Reader's summary, Notify Me's checks and New Boost from Description run on the same model, outside the Settings › Max switches: each is a command the person asks for. See [page-tools.md](page-tools.md).

## Ask AI in the Command Bar

Settings › Max also holds "Ask AI in the Command Bar" (`showsAISearchSuggestion`, off by default), in its own card below the features. It needs no Apple Intelligence and stays out of Turn On All: the command bar's Ask row opens the typed text on the assistant's site, which is chosen per profile in Settings › Profiles › Search (`aiSearchProvider`). The row's picture and description name that assistant; the picture is drawn in its colors (`commandBarColor`, a light tint for the tile).

## The GPUI shell

The shell (docs/gpui-shell.md) runs the same features from `Desktop/openarc-shell/src/ui/window/max.rs`, with the same settings. Its tasks go through one interface, `crate::intelligence`, to one of two models:

- **Apple Intelligence**, on the Mac: the tasks above through the Mac app (`GPUIShell/BrowserGPUIIntelligence.swift`).
- **The person's ChatGPT plan**, on Windows and Linux, and on the Mac when Settings › Max › Model says ChatGPT (`browser.settings.maxProvider`: `apple`, the default, or `chatGPT`). The AppKit interface stays on Apple Intelligence.

The ChatGPT tasks are the Mac app's, with the same prompts, request JSON and answers, so every feature behaves alike: Tidy Tabs, Tidy Tab Titles, Tidy Downloads, 5-Second Previews, Instant Links, Ask on Page, Summarize, Notify Me's verdicts and New Boost from Description. The Rust core holds them (`openarc_core::max_chatgpt`): the instructions and prompts (a test checks them against the Swift sources), the typed answers as strict JSON schemas, the Responses API request, the server-sent events, the checks of the answers (`max_text`, as on the Mac), the model choice and the rate limits. `crate::intelligence::chatgpt` sends them to `POST /v1/responses` with the chat's Sign in with ChatGPT ([chat.md](chat.md)): the access token from the chat's `auth.json`, renewed with its refresh token when it expired (under the agent's lock, keeping the agent's own if it renewed first). Summaries and answers stream; the native layer reads the answer as it comes (`openarc_native::stream_request`: libcurl on the Mac and Linux, WinHTTP on Windows).

- **Model.** The lightest one the plan lists (`GET /v1/models`): an ID with "luna" first (not the decision models), then "nano", "mini" and "terra", the newest of each; never the chat's model. Reasoning effort is `low`. Models that do not write text (speech, pictures, search, decisions) are left out. When the list does not load or names none of these, `gpt-6-luna`, then `gpt-6.1-terra`. The choice is kept a day in the chat's folder (`max-model.json`); a model the API refuses as not the plan's is noted there and the next one tried at once.
- **What goes out.** Only what the Mac task reads: tab titles and hosts, a title and address, a file name with its address and page title, the page text a summary, answer, preview or Notify Me check works from (trimmed as on the Mac), the page outline a Boost is written from. Requests carry no temperature, output limit or stored conversation (`store: false`), which Sign in with ChatGPT does not take.
- **When it runs.** Only while someone is signed in and the feature's switch is on; never for an incognito window (Summarize and New Boost from Description say so there). Background tasks (Tidy Tab Titles, Tidy Downloads, previews, Notify Me) are rate limited to six at once and one every five seconds after; the ones the person asks for to ten, then one every two seconds.
- **Settings › Max.** Without a sign-in a note says Max runs on the ChatGPT plan, with Sign in with OpenAI, which starts the chat's own sign-in. Signed in, it names the account. The intro, the privacy line and the answers' captions name ChatGPT (`*.chatgpt` strings).

`OPENARC_MAX_OPENAI_URL` sends the requests to a stand-in for checks. See the Max entry in [gpui-parity.md](gpui-parity.md).

## Checking

Unit tests: `Tests/OpenArcTests/BrowserMaxTests.swift`; the ChatGPT tasks in `openarc_core::max_chatgpt`'s tests. `linux_check.py` and `windows_check.py` run Tidy Tabs and Summarize on the ChatGPT plan against `chat_stub.py`, which takes only the lightest model of its list at low reasoning (`max-*` steps in `checks.py`). Live checks need Apple Intelligence on: run an isolated copy as `script/smoke_test.sh` does, set `browser.settings.max` in its defaults domain, and drive it with the agent CLI (`openarc commandbar`, `openarc command tidyTodayTabs`, `openarc hover`) and cua-driver. The parity run's `max-*` steps (`script/gpui_shell/parity.py`) do this for both interfaces on the fixture's `max/` pages.
