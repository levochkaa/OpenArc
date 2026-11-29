# Rust core

`Core/` holds OpenArc's platform-neutral browser logic in Rust. The Mac and iOS apps call it from Swift through
[UniFFI](https://github.com/mozilla/uniffi-rs); Android (Kotlin, through UniFFI) and the Windows and Linux apps
(C++ inside our Chromium fork, through `cxx` or the C ABI) will call the same code. The UI, view models, page
engines and system services (Keychain, file pickers) stay native on each platform.

## Layout

| Path | What it is |
| --- | --- |
| `Core/openarc-core` | The core: a `staticlib` with UniFFI exports. |
| `Core/openarc-sync-protocol` | Sync protocol constants: push versions, placements, batch and body limits, expiry intervals, boost limits. `Backend` depends on it too, so the server and the clients agree. |
| `Core/uniffi-bindgen` | The bindings generator, pinned to the core's UniFFI version. |
| `Sources/Core/Generated` | The Swift bindings, checked in: `openarc_core.swift`, `openarc_coreFFI.h`, `module.modulemap`. |
| `script/rust_core.sh` | Builds the library and keeps the bindings current. |

What the core does today:

- `web::navigation`: what the address bar does with typed text, an address or a search (`BrowserNavigationResolver`).
- `web::internal_urls`: `openarc://` pages and their `chrome://`, `arc://`, `dia://` aliases, and the addresses the
  Chrome engine loads and shows (`BrowserInternalURLNormalizer`, `BrowserChromeEngineInternalURLs`).
- `web::search_engine`: the engines of Settings ▸ Search and their results pages (`BrowserSearchEngine`).
- `web::display`: the short and full forms of an address in the toolbar and the sidebar (`BrowserURLDisplayFormatter`).
- `web::tracking`: tracking parameters Copy URL leaves out (`BrowserTrackingParameters`).
- `web::domain`: public suffixes and registrable domains from the Public Suffix List (`BrowserPublicSuffixDomainParser`,
  `BrowserFilterDomains`), which replaced the SwiftDomainParser package.
- `sync::outbox`: canonical v2 session entities, the server baseline with applied events, replay of queued push rows
  over it, and the resulting app session (`BrowserSyncOutboxProjection`, `BrowserSyncOutboxBaseline`). An ACK reuses
  the last replay instead of replaying the rest of the queue (`CoreSyncReplayMemo`, `BrowserSyncOutboxReplayMemo`).
- `sync::semantic` and `sync::folders`: protocol version 3 and 4 operations between two sessions, their replay over
  canonical values, and the v4 session with pinned folders (`BrowserSyncSemanticProjection`,
  `BrowserSyncFolderProjection`).
- `sync::dates`: activity dates on the wire as ISO 8601 strings (`BrowserSyncActivityDates`).
- `sync::model`: session and protocol records the projections read and write; the default Space's ID and icon
  (`BrowserSessionDefaults`).
- `sync::codec`, `sync::json`: reads and writes JSON matching the app's `Codable` types for queue rows (protocol versions 2 to 7), server events, push and pull bodies and receipts, the outbox, boost and mobile tab baselines, archive entries, tabs, and Split View groups.
- `sync::boosts`, `sync::mobile_tabs`, `sync::expiry`, `sync::archive`: computes boost and mobile tab baselines with queued writes applied (`BrowserSyncBoostState`, `BrowserSyncMobileTabState`), builds expiry requests and archive entries from a server recovery copy (`BrowserSyncExpiryRecovery`), computes archive entry digests, and enforces Split View group rules.
- `store`: the profile's SQLite database (session, preferences, tab archive, notes, sync account, outbox, and baselines) on `rusqlite` (`BrowserSQLiteSessionStore`).
- `sync::service`: account checks, service state, and pull/push logic: protocol version negotiation, bootstraps from cursor zero, receipt checks, acknowledgements, and automatic expiry (`BrowserSyncService`).
- `sync::wire`: push and pull request bodies (gzipped from 1 KiB) and server responses as bytes, for any transport (`BrowserRemoteSyncClient`).
- `sync` (module root): the protocol constants above, for `BrowserSyncService`, the expiry models, and boost records.
- `import`: reads other browsers' data—installed browsers and their file locations, profiles, bookmarks, history, saved passwords, cookies, Chromium site searches, and Spaces. Covers Chromium browsers, Firefox and its forks, Safari ZIP exports, the WebKit apps Yab, Vane, and Search, and the sidebars of Arc, Cra, and Crest (`BrowserBookmarkImportSource`, `BrowserProfileImporter`, `BrowserImportedSidebar`, `BrowserFirefoxProfile`, `BrowserWebKitAppImport`, `BrowserSafariArchive`, `BrowserSiteSearchImport`). The platform supplies the folders to read, the keychain secret a Chromium browser seals its values with, and whether it draws a symbol of a given name.
- `search`: the search index for the command bar and history (`BrowserSearchIndex`), the engine's history with this session's pages, imported pages, and saved page icons (`BrowserChromiumHistoryStore`), and row formatting for a page's title and address (`BrowserCommandSuggestion.address(for:)`, `addressText(for:)`, `cleanedPageTitle(_:urlString:)`).
- `bookmarks`: OpenArc's bookmarks in the engine's `Bookmarks` file, in Chromium's format. Handles the bar, Other, and Mobile roots, IDs, GUIDs, dates, and the MD5 checksum (plus SHA-256 when the file has one), and keeps unknown fields as they are (`BrowserChromiumBookmarkStore`, `BrowserBookmarkSearch`).
- `store::snapshots`: profile database restore points (`BrowserSessionSnapshots`). Takes a copy with `VACUUM INTO` at launch at most once a day and keeps the last 10. A restore runs on the next launch and keeps a copy of what it replaces first.
- `captures`: captures saved to the Library (`BrowserCaptureStore`), including their PNG files and `Captures.json` written in the same format as `JSONEncoder`. `tests/fixtures/capture-index.json.gz` holds 200 index files Swift wrote and 8 it read; the core matches them.
- `site_search`: command-bar site searches (`BrowserSiteSearch`, `BrowserSiteSearchImport`): built-in list and chip colors, keyword matching (exact match, else shortest keyword starting with two or more typed characters), results address with Chromium query encoding, same-address checks, merging imported searches, converting Chromium keyword templates, and trimming the site name from results page titles. `tests/fixtures/site-search-cases.json.gz` holds Swift model outputs for 400 made-up searches of each kind; the core matches them. Keyword matching is about 18x faster than Swift.
- `account`: OpenArc account sign-in rules (`BrowserAccountStore`, `BrowserSignInChallenge`): web sign-in address with PKCE challenge (RFC 7636), callback code or error, typed email and six-digit code, and Sync switch action per binding state. The platform still runs the sign-in page, native Sign in with Apple, and the keychain. Core outputs match the Swift store answers in `tests/fixtures/account-cases.json.gz`.
- `share`: shares a Space, folder, or quote by link (`BrowserShareConversion`, `BrowserShareLink`), converting the sidebar tree to a shared list (folder depth 8, 1000 items, 12 KiB images) and back to the tree OpenArc adds, along with `openarc://share/<id>` links, PNG data URLs, shared Space icons, and color luminance. The platform publishes and reads links on the server, draws icons, and keeps favicon bytes; the core only weighs favicons and names the kept ones by tab index. Core outputs match the Swift answers in `tests/fixtures/share-cases.json.gz`, including 4,522 base64 strings as `Data(base64Encoded:)` reads them. Also includes internal `base64` matching Foundation's behavior: accepts any number of trailing `=` once the text before them fills its last group, reads a run of `====` alone as one zero byte, and skips the middle byte in a last group with `=` third.
- `extensions::store`: Chrome Web Store and Firefox Add-ons rules (`BrowserWebExtensionStoreItem`, `BrowserAMOAddon`, `BrowserChromeUpdateResponse`, `BrowserWebExtensionVersion`, `BrowserWebExtensionUpdateSchedule`): store-page extension matching, package and update-check addresses, trusted download hosts, Google update XML parsed as `XMLParser` reports it (broken documents keep updates parsed before the fault), AMO add-on JSON as `JSONDecoder` reads it, version ordering matching `compare(_:options: .numeric)` (canonically equal text is equal, decimal-digit runs in any script compare by value, and the rest compares by code point; digits with combining marks compare as characters, and Roman, circled, superscript, and Han numerals compare as characters, where Foundation compares their values), and the daily update check. `tests/fixtures/web-extension-store-cases.json.gz` holds the Swift reference outputs, including 400 damaged update responses; the core matches them and a live response from Google's service. Internal `foundation_json` parses JSON like `JSONSerialization` and `JSONDecoder` (one trailing comma allowed in arrays and objects; first duplicate key wins) and now backs the importers; it parses 5 MB in about 16 ms vs. 25 ms for `JSONSerialization`. UTF-16 and UTF-32 documents convert to UTF-8 first, using `JSONSerialization` encoding detection: a byte order mark (a UTF-32 little-endian mark reads as UTF-16), or, past four bytes, where the zero bytes fall.
- `extensions::manifest`: parses extension manifests for the install prompt and Settings (`BrowserWebExtensionManifest`, `BrowserWebExtensionPermissionText`). Strips Chrome's `//` and `/* */` comments character by character as Swift did (line comments now also end at CRLF; Swift's ran to the end of a CRLF file, breaking those manifests), reads JSON as `JSONSerialization` does, extracts name, version, Gecko ID, permissions, match patterns, keys and permissions WebKit lacks with their prompt names, and builds the prompt's permission and site lines. Handles iOS background rewrites: makes a persistent Manifest V2 page non-persistent, and runs a service worker as page scripts after the shim, loading its literal `importScripts` files—or else the numbered webpack chunks beside it—first. The platform reads and writes files. The core writes rewritten manifests with sorted keys; they match Swift's as JSON values, since `JSONSerialization` orders keys by collation and formats numbers its own way. Matches Swift on 300 made-up manifests, 88 worker scripts, 100 permission lists, and 41 match patterns in `tests/fixtures/extension-package-cases.json.gz` (12,000 more manifests before the switch). Reading a 3 KB manifest takes 38 µs instead of 88 µs; rewriting a 100 KB service worker's manifest takes 2.4 ms instead of 11 ms.
- `extensions::package`: verifies downloaded packages (`BrowserCRXPackage`, `BrowserXPIChecksum`, `BrowserProtobufReader`). Parses the CRX3 header and its protobuf fields, derives the extension ID from the publisher key, selects required proofs (every publisher proof whose key hashes to the ID, then every store proof when a store key is set) with matching error order, and checks AMO's `sha256:<hex>` checksum. The platform implements `CoreSignatureVerifier` with native crypto (Security for RSA, CryptoKit for ECDSA) over the SHA-256 digest the core computes once, and hashes add-ons itself; the core returns the archive start offset instead of copying the archive. Matches Swift on 274 packages in the same fixture (signed with 1024- to 4096-bit RSA keys, P-256 keys, or damaged), replaying Swift's signature checks in order, and on 60 add-on checksums (1,842 more packages before the switch). Verifying a 5 MB package takes 1.8 ms instead of 3.1 ms; an add-on checksum takes the same 1.4 ms.
- `notes`: notes stored as Markdown (`BrowserNote`, `BrowserNoteURL`, `BrowserNotesStore` search and snippets, `BrowserNoteMarkdown`, `BrowserNoteInlineMarkdown`, `BrowserNotesExport`, `BrowserNotesImport`). `notes::markdown` reads a line's block and inline marks into text runs for the platform to style, writes runs back as Markdown, and provides plain text, picture IDs, list markers, and block and inline typing shortcuts. `CoreNotesIndex` holds folded words for search, so searches no longer re-read every note. Exports get file names and picture paths from the core; imports get titles, bodies, and local picture references. The platform still draws and edits rich text, reads HTML and files, and stores notes. The core matches the Swift answers in `tests/fixtures/notes-cases.json.gz` plus 4,000 more lines checked before the switch, and preserves characters outside the Basic Multilingual Plane (such as emoji) that the Swift writer split into halves turning into U+FFFD on save. On a 500-paragraph note, building rich text takes 27 ms instead of 121 ms, writing Markdown 12 ms instead of 53 ms, and plain text 2 ms instead of 117 ms.
- `profiles`: profile list (`BrowserProfileStore`, `BrowserProfile.displayName`) and profile backups (`BrowserProfileBackupArchiver`). The core reads and writes Chromium's `Local State` matching `JSONSerialization` output, OpenArc's `OpenArc Profile Names.json` and `OpenArc Deleted Profiles.json`, and the profile folders; backups zip the profile folder with `Local State` and a manifest. `tests/fixtures/profile-cases.json.gz` stores the lists and files the Swift store produced across 60 synthetic change sequences; the core writes the same bytes except for the `active_time` clock, and matched 400 more sequences plus a copy of this Mac's `Local State` before the switch. Backups match the ZIPFoundation archives in entries, contents, permissions, and symlinks.
- `sidebar`: the sidebar tree (`BrowserSidebarTabTree`) and drop plan (`BrowserSidebarMovePlan`), covering Favorites, each Space's pinned tabs and folders, and its other tabs as containers of ordered items, ranks, and the plan that moves dragged tabs or a folder before a sibling. The tree numbers its ids and keys its maps with a fast hasher (`fasthash`), building a 3,000-tab tree in 0.26 ms. `BrowserSidebarTabTree` keeps its Swift API over a core tree, copying before changing a shared one. `tests/fixtures/sidebar-cases.json.gz` holds the Swift model's trees, ranks, and plans for 150 made-up sidebars with folders, cycles, and missing folders; the core matches those and 1,500 more. With 3,000 tabs, building the tree takes 0.74 to 1.03 ms instead of 1.9 ms, and a drop plan takes 1.4 to 1.6 ms instead of 3.3 ms; with 300 tabs, both are as fast or faster.
- `command_bar`: ranks the command bar list (`BrowserCommandBarModel`, `BrowserCommandSuggestion`) in order: top hit (address completion, open tab, or command), search for the text, Ask row, pages starting with the text, other pages alternating with search engine suggestions, and trailing commands and actions. Merges open tabs of the same page into one row and keeps each page or text row once. Also computes the field text, inline completion, and the key that names a page, while the platform supplies candidates, resolves text and engine suggestions, and loads them. `tests/fixtures/command-bar-cases.json.gz` holds Swift lists for 300 made-up keystrokes; the core matches them and 4,000 more, taking 43 µs per keystroke instead of 77 µs.
- `split_view`: Split View group rules (`BrowserChromeModel+SplitGroups`): each tab belongs to at most one group, Favorites cannot join, the container (Space, section, folder) with the most members keeps the group (ties go to the focused member's container, then the earliest member's), groups hold 2–4 panes, and a changed group drops its sizes and any focus outside it. Also handles a tab leaving its group, picking the focused pane after a close, and moving a pane with its size; only tabs named by a group cross the bridge. Matches the Swift outputs for 1,500 synthetic windows in `tests/fixtures/split-view-cases.json.gz`, and checks a 3,000-tab window in 0.09 ms (down from 0.14 ms).
- `arrangement`: computes what Undo puts back after a sidebar edit (`BrowserChromeModel+ArrangementUndo`)—the items to move back (those that changed container plus the fewest reordered within one, keeping the longest increasing run of their old positions) and the Split View groups to restore (other groups lose members taken by restored groups). The platform records arrangements and moves rows back through the ordinary drop path. Core matches the Swift answers for 1,500 made-up edits in `tests/fixtures/arrangement-cases.json.gz`; finding moved items among 3,000 rows takes 0.49 ms instead of 0.55 ms.
- `tab_selection`: chooses which tab a window shows (`BrowserChromeModel`, `BrowserChromeModel+SidebarItems`). Each Space orders rows as pinned tabs, then temporary tabs; Favorites have no row. When the shown tab closes, it picks its split pane, else the latest selected tab still in the sidebar, else the row taking its place, else the row before it. It also handles each Space's shown tab after a restore or remote change (current tab while it has a row, else the recorded row, else the old window-wide index, else the first row with a page), the tab a selected Space shows, row indices recorded by sessions, Next/Previous Tab and Space wrapping, the Space selected after a delete, trimmed Space and folder titles, the four warm tabs of other Spaces, the tabs reported to extensions, and the translator language. Output matches Swift across 400 synthetic windows in `tests/fixtures/tab-selection-cases.json.gz` (18,000 more checked before the switch). With 3,000 tabs, closing a tab picks the next one in 0.10 ms instead of 0.14 ms, the extension report takes 0.12 ms instead of 0.45 ms, and session indices take 0.11 ms instead of 0.28 ms. It also orders up to five tab-switcher cards (the shown tab, recently selected tabs, then the rest by last use, counting a Split View as one card), matching Swift's output on 500 synthetic windows in `tests/fixtures/tab-switcher-cases.json.gz` (plus 30,000 more before the switch) and cutting 3,000-tab runtime from 34.7 ms to 1.3 ms because Swift rebuilt a map of all tabs for each card.
- `pinned_url`: resolves the return URL for a pinned tab or Favorite (`BrowserChromeModel`) — trims typed text, uses `openarc://` for internal pages, keeps URLs with a scheme as written, and resolves anything else as the address bar does; picks the URL kept after a move (none for temporary tabs, the pinned URL while pinned, otherwise the current URL); and checks whether two URLs name the same page (ignoring scheme and host case and a bare `/` path). Matches Swift on 600 generated cases in `tests/fixtures/pinned-url-cases.json.gz` (100,000 more were checked before the switch, which caught the core encoding `:` in passwords where URLComponents keeps it; fixed in `web::components`). About 1.6 times faster than the Swift code.
- `session_restore`: decides what `BrowserChromeModel` keeps from a saved session—Spaces and pinned folders with trimmed, deduplicated IDs, keeping only folders in the window's Spaces under a same-Space parent—and validates folder links after a restore or remote change: in order, a folder cannot sit inside itself, below itself, or in another Space's folder; a tab belongs to a folder only as a pinned tab in that folder's Space; and every pinned tab keeps its normalized pinned page. The app keeps and localizes default titles and icons. Matches the Swift results for 500 generated sessions in `tests/fixtures/session-restore-cases.json.gz` (50,000 more were checked before the switch). The link check reads the core tab list and takes 0.21 ms for 3,000 tabs instead of 0.44 ms. It also builds the tab that Undo or Restore Last Closed Tab restores (`history_restore`): in its Space, or for a closed tab only in the selected or first Space; archived tabs return as temporary with the archive's page; a tab keeps its folder while that folder stays in the Space and its sibling rank while both stay—matching Swift on 400 made-up restores in `tests/fixtures/history-restore-cases.json.gz` (40,000 more before the switch), while Swift still assembles the session write because sending a 3,000-tab session across the bridge costs about 1 ms each way, more than the Swift code takes.
- `tab_moves`: moves tabs to a section row index for the index APIs (`BrowserChromeModel.indexedTabMovePlan`: Duplicate Tab, Move to, scripting). Window tabs order as Favorites, then each Space's pinned rows and temporary tabs in Space order, then tabs from unknown Spaces. A single tab moves to any section and counts its old row when staying in the same section; multiple tabs move together into pinned rows in window order. Moves into a folder land among that folder's tabs, and moved tabs keep their pinned page from `pinned_url`. Returns the new order as core tab list indices, the moved tabs' updated fields, and whether anything changed. Matches Swift output across 1,600 synthetic moves in `tests/fixtures/tab-move-cases.json.gz` (plus 96,000 before the switch, including duplicate Spaces and repeated tab IDs). Moving with 3,000 tabs takes 0.25 ms instead of 0.59 ms. New Folder from tabs (`createPinnedTabFolder`) uses it too: it moves the selected Space's tabs, pinned rows first, to the first pinned tab's position, and `roots_with_new_folder` on the sidebar tree places the folder at the first root row holding one of those tabs; this matches the Swift output across 400 synthetic windows in `tests/fixtures/folder-grouping-cases.json.gz` (plus 24,000 before the switch) and takes 0.28 ms instead of 0.59 ms for 3,000 tabs.
- `content_blocking`: the built-in blocker (`BrowserFilterList`, `BrowserFilterEngine`, `BrowserContentRuleListCompiler`, `BrowserContentBlocking`), covering EasyList's Adblock Plus syntax parsed character by character as Swift does, the engine that indexes network filters by host and rarest word to evaluate requests, document exceptions, and element-hiding CSS, WebKit content rules compiled from a list, per-site list settings, and `CoreContentBlocker` for Chromium's network thread. Matches Swift output for 3,000 filter lines, two lists, 1,500 requests, 90 pages, and 40 settings changes in `tests/fixtures/content-blocking-cases.json.gz`, and, before the switch, for the three shipped lists (about 108,000 network and 47,000 element-hiding rules) plus 20,000 more lines and 5,000 requests; `OPENARC_CONTENT_BLOCKING_FIXTURE` runs a larger fixture. `JSONEncoder` orders rule keys by a per-process hash seed, so rules compare as JSON values. Parsing and indexing EasyList takes 46 ms instead of 739 ms, compiling its WebKit rules 177 ms instead of 898 ms, 2,000 request checks 5.8 ms instead of 8.3 ms, and building a new hiding script 1.1 ms instead of 14.7 ms. Hiding scripts reach hundreds of kilobytes, so the Mac app caches them under `hiding_script_key`, which names the settings and lists used to build them.
- `boosts`: site Boosts (`BrowserBoosts`, `BrowserBoostStyle`, `BrowserBoostSyncMerge`, and the sync style bounds of `BrowserSyncBoostModels`): host and closest-domain lookup, edits that drop duplicate or blank zaps and no-op settings, stylesheets (font, case, size, colors, tint), scripts for both engines (style, JavaScript, WebKit per-host wrappers, zap scripts), open-page refresh decisions after a change, and writes and merges between local Mac boosts and synced boosts. `CoreBoostCatalog` holds a list in the core, and the Mac app caches the last three catalogs so lookups and new documents send nothing across. Matches Swift output bit for bit on 120 synthetic cases in `tests/fixtures/boost-cases.json.gz` (9,000 more before the switch) when inputs are numbers JSON represents exactly; `JSONEncoder` orders tint-literal keys by a per-process hash seed, so script tests compare that literal as a value. New-document scripts drop from 74 µs to 6.6 µs, WebKit scripts for 30 boosts from 2.6 ms to 0.25 ms, and refreshing 3,000 tabs after an edit from 16.5 ms to 7.5 ms.
- `link_routing`: routes links from other apps to a Space or the small window (`BrowserLinkRouting`) and checks whether two addresses share a site. First matching rule wins: site rules match the host, subdomains, a sub-path, and the port when specified; text rules match the URL with or without percent escapes. Same-site checks keep the common second-level label on two-letter country domains. Links arrive as `URL.absoluteString` and parse as `URL` parses them (host, port, decoded path). Matches Swift on 400 synthetic cases in `tests/fixtures/link-route-cases.json.gz` (24,000 more before the switch); 200 routes take 0.85 ms instead of 2.5 ms.
- `site_permissions`: per-site permission rules (`BrowserSitePermissions`) — storage origin (lowercased scheme and host, default port omitted), prompt display origin, the Peek a request's tab names, and per-profile saved or cleared camera and microphone decisions (any denial wins; an unanswered type leaves the request open). OS prompts for macOS camera, microphone, location, and notification access stay platform-specific. Matches Swift output on 500 synthetic requests in `tests/fixtures/site-permission-cases.json.gz` (30,000 more before the switch).
- `toolbar`: top toolbar item rules (`BrowserToolbarConfiguration`): reading stored item names (dropping unknown ones, allowing only flexible space twice), listing remaining palette items, and moving, inserting, and removing items. Items cross the bridge as stored names; Swift passes its known command IDs and palette. Bar layout stays in the view because layout math runs in 0.4 µs in Swift, which is less than a bridge call. Matches Swift output for 500 synthetic toolbars and edits in `tests/fixtures/toolbar-cases.json.gz` (30,000 more before the switch).

The Swift types in parentheses keep their API and call the core, so callers did not change.

## Addresses as Foundation spells them

`web::components` parses and rebuilds addresses by RFC 3986 with the rules of Apple's `URLComponents` on macOS 26:
characters a component does not allow are percent-encoded, a non-ASCII host is IDNA-encoded (UTS 46, nontransitional,
no STD3 rules), and a valid address stays byte for byte as typed (`https://Google.co`, no trailing slash added).
`web::ip` reads IP addresses as the Network framework does (`127.1`, `0x7f.1`, a zone after `%`). The WHATWG parser of
the `url` crate would canonicalize differently, and stored sessions, history and sync already hold Foundation's form.

`Core/openarc-core/tests/fixtures/web-addresses.json` records what the Swift code answered for 223 typed inputs,
103 addresses, 32 queries for every search engine and 52 hosts. `tests/web_addresses.rs` checks every function
against it. The fixture differs from the old Swift answers only where the Public Suffix List of the `psl` crate is
newer than SwiftDomainParser's (`home.arpa`, `*.bd`) or reads Punycode suffixes (`xn--p1ai`), and for hosts with an
empty label, which now have no registrable domain.

## Sync projections as Swift computed them

`Sources/Browser/BrowserSyncCoreBridge.swift` converts between the app's types and the core's records. Database rows and the wire both use the core's codecs.

Strings compare as Swift compares them (`sync::text`): by canonical equivalence, so a title or address that changed
only its Unicode normalization ("é" as `U+00E9` or as `e` + `U+0301`) is not an edit, and ties in sibling order break
by the NFC form. Identities (the keys of maps and sets) compare byte for byte. Swift's dictionaries merge two IDs
that differ only in normalization; the core keeps them apart.

`sync::dates` parses dates as `Date.ISO8601FormatStyle` in `swift-foundation` 6.2 does (the version macOS 26 and iOS
26 ship): it accepts `2026-02-30`, `T25:00:00`, `GMT+3`, and trailing text after the zone, counts days before 15
October 1582 in the Julian calendar, and runs the same floating-point steps so a parsed time matches `TimeInterval`
to the bit. Newer `swift-foundation` is stricter (it rejects `T25:00:00`); the core keeps the 6.2 behavior so results
no longer depend on the OS version. Dates are written as `ISO8601DateFormatter` writes them: whole seconds, UTC.

`Core/openarc-core/tests/fixtures/sync-projections.json.gz` holds 70 random sessions, edits, move intents, queues,
and server event streams in wire format, with Swift's answers for every projection, plus 88 date strings to parse
and 232 dates to compare, project or write. `src/sync/fixture_tests.rs` checks the Rust code against them. Before
the switch, it also passed 1,800 more cases; `OPENARC_SYNC_FIXTURES` names extra fixture files (comma-separated,
plain or gzip JSON) for such a run.

## JSON as JSONEncoder writes it

Foundation's `JSONEncoder` wrote the stored rows and digests, so `sync::json` emits the same bytes. A `Double` formats as `Double.description` without a trailing `.0` (`1`, `0.5`, `1e+16`, `2.5e-07`). Strings escape quotes, backslashes, control characters (`\b`, `\t`, `\n`, `\f`, `\r`, others as `\u00XX`), and slashes unless the format disables slash escaping. Sorted keys order by UTF-8 bytes. Without sorted keys, Swift's key order depends on each process's hash seed, so nothing compares those bytes; the core writes keys in declaration order. Archive receipt digests (SHA-256 of an entry with sorted keys and unescaped slashes) and expiry import identities depend on these bytes and match Swift's output.

Decoding matches each `init(from:)`: which keys are required, which may be `null`, which bad values fail the whole record, and which drop individually (boost styles, Split View groups).

Mobile tab dates parse as `ISO8601DateFormatter` parses them on macOS 26 through ICU: fields of one or more digits, hour `24`, days that overflow their month, Julian days before 15 October 1582, milliseconds (extra fractional digits are truncated), and `Z`, `GMT`, `UTC`, or an offset.

`Core/openarc-core/tests/fixtures/sync-codecs.json.gz` stores 6,656 inputs with Swift's expected output: valid and broken records of every type, re-encoded (sorted keys, with slashes escaped and unescaped) or refused, and 1,200 archive search strings, folded. `src/sync/codec_tests.rs` checks the core against this fixture, and `OPENARC_CODEC_FIXTURES` names extra fixture files. Two differences remain: Swift dictionaries merge keys that differ only in Unicode normalization, and mobile tab dates with a year outside `1` to `99999` diverge.

## The profile database

`store` keeps `OpenArc.sqlite` on the schema and migrations GRDB created: the same migration identifiers in `grdb_migrations`, the same SQL, and GRDB's rules (each migration commits alone with foreign keys off and checks them first; foreign keys on; a busy database fails at once). Every call runs in one transaction, so a session and the sync rows it queues commit together or not at all.

On Apple platforms, `rusqlite` links the system SQLite that GRDB uses. Two SQLite copies in one process would drop each other's file locks, and the app's other stores still use GRDB while tests open the profile file with GRDB next to the core's connection. The `bundled-sqlite` feature builds SQLite in for platforms without one.

Archive search folds text like Foundation's `folding(options: [.caseInsensitive, .diacriticInsensitive])` (`sync::text::fold_search`): decompose, drop marks after Latin, Greek, and Cyrillic letters, drop only combining diacritical marks after other letters and none after an uppercase letter of another script, case-fold, and recompose. Marks after letters of other scripts and leading marks can fold differently; the codec fixture holds 1,200 realistic strings that match.

`Core/openarc-core/tests/fixtures/session-schema.txt` records the schema the app's GRDB migrator leaves. `src/store/tests.rs` checks a new database against it, and `OPENARC_SCHEMA_STEPS` points to a folder of databases left after each of the 22 migrations, each of which must upgrade to the same schema. `OPENARC_STORE_PROFILE` names a copy of a real profile database: every stored record must be readable, every archive entry must match the digest in its receipt, and re-saving the stored session must queue nothing. The Swift store tests, which open the file with GRDB, inject failing triggers, and check rollbacks, run against the core.

## The sync service

`CoreSyncService` holds the state `BrowserSyncService` previously held: the session, whether the app is active and its writes succeed, the generation that invalidates older responses, the push versions offered by the last pull, the pending pull and push, and the automatic expiry schedule with its backoff for the server's response limit.

A pull or push runs as a `CoreSyncJob`. The platform resumes the job with the result of its last effect (an HTTP exchange through `BrowserSyncRemoteServing`, a pause in user input, or the expiry candidate scan off the main thread) until it finishes. Between effects, the job calls the store and the platform's `CoreSyncHost` directly (the keychain session, the appliers that show synced state, error reports, and retries) on the resuming thread (the main actor on Apple platforms). It never holds a lock across those calls, so an applier can call back into the service.

The platform keeps the transport, the timers (push debounce, polling, retries with backoff), and the worker that runs one job at a time. On other platforms, this is the part to write again.

The Swift service tests run against the core with fake transports. `script/test_swift_sync.sh` runs 33 scenarios against the production server (`OPENARC_SYNC_TEST_SSH_HOST` runs it on a host with Docker).

## Other browsers' data as Foundation read it

The importers read files the same way the Swift readers did with Foundation and GRDB (`import::foundation`):

- JSON values cast as `JSONSerialization` bridges them in Swift: a number or Boolean reads as `Double`, a whole number as `Int`, and 0 and 1 as `Bool`.
- Trimming uses Foundation's whitespace sets, which include U+200B ZERO WIDTH SPACE.
- File dates round like a `Date` counting from 2001.
- Databases are copied with their `-wal` and `-shm` files before reading, because the other browser may be running. Columns convert as GRDB converts them (text from a UTF-8 blob, a whole real as an integer).
- Chromium values open with AES-128-CBC using the key PBKDF2 derives from the keychain secret. Padding comes off as CommonCrypto removes it: if the last byte is 1 to 16, that many bytes are dropped without checking the rest. Values not made of whole blocks do not open; CommonCrypto would read memory past them.

Swift read Netscape bookmark files (Safari's export) through `XMLDocument`'s HTML tidying, so `import::netscape` builds the tree tidying leaves:

- The charset comes from the `content` meta tag; anything other than UTF-8 reads as Windows-1252.
- Without a charset, text keeps only ASCII unless the file has Netscape's own attributes such as `ADD_DATE`.
- A `dt` that receives a block becomes a `dd`; other list children go into a `dd`.
- Inline elements closed by a block's end tag reopen at the next content, matching tidying's inline stack.
- Runs of whitespace collapse. Headings with neither text nor attributes are dropped.
- Addresses are percent-encoded as tidying writes them.

Tidying keeps one leading space on some addresses depending on the preceding text, and handles a tag written inside another tag in its own way. This reader drops that leading space and does not follow those tags.

`Core/openarc-core/tests/fixtures/import-cases.json.gz` holds 200 made-up homes: other browsers' files, databases (as SQL), archives, the calls made on them, and the recorded Swift answers (2,409 calls). `src/import/fixture_tests.rs` builds each home and checks the core against those answers; `OPENARC_IMPORT_FIXTURES` names extra fixture files. Before the switch, the core also matched 2,100 more homes (about 26,500 calls) and a recording of a developer Mac's browsers (2,454 calls on Arc, Dia, Chrome, Aside, Cra, Crest, Zen, Yab, and Search; Vane's container stays out because reading it asks for access). Swift's dictionaries merge addresses and identifiers that differ only in Unicode normalization, and Safari history entries visited at the same moment come out in hash order. The core keeps those addresses apart and orders tied entries by address.

## The search index and history

`search` normalizes text the same way Foundation's `folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive])` did. Wide and narrow forms map to their standard characters, with three Foundation exceptions: it keeps the ideographic space and the fullwidth macron, folds halfwidth Hangul to conjoining jamo, and leaves a halfwidth voiced mark after its kana unchanged. Words are runs of letters and numbers matching Swift's `Character.isLetter` and `isNumber`, which inspect a character's first scalar.

The history store reads Chromium's `History` and `Favicons` databases. Reads never wait on the engine's lock. While the engine writes, the store answers from its in-memory index. The core builds that index on its own thread, and the store holds no lock while reading from disk.

`Core/openarc-core/tests/fixtures/search-cases.json.gz` stores the Swift outputs for 291 texts, 160 word pairs, 80 indexes with 480 queries, 200 addresses, 200 titles, and 40 histories of up to 12 steps each (971 answers). `src/search/fixture_tests.rs` checks the core against these fixtures, and `OPENARC_SEARCH_FIXTURES` points to extra fixture files. Before the switch, the core also matched 2,811 additional answers and a copy of a real profile's history (2,798 pages). On that copy, suggestions for a keystroke took 0.09 to 0.14 ms, compared with 0.22 to 0.36 ms in Swift.

## The bookmarks file

`bookmarks` writes the file to match `JSONSerialization` with pretty printing, sorted keys, and unescaped slashes. It uses two-space indentation, `"key" : value`, and empty arrays or objects split over two lines. Whole numbers have no fraction, other numbers use C's `%.17g`, and non-ASCII characters stay as they are.

`Core/openarc-core/tests/fixtures/bookmark-cases.json.gz` records 80 made-up files (from missing and corrupt to ones with unknown fields), up to 12 changes each, and the bytes the Swift store wrote after each change. The store ran with a clock and GUIDs that the test repeats. `src/bookmarks/fixture_tests.rs` checks the core against them byte for byte, and `OPENARC_BOOKMARK_FIXTURES` names extra files. Before the switch, the core also matched 300 more files and a copy of a real profile's file.

## Records across the bridge

`script/rust_core_bindings.py` patches the UniFFI-generated Swift bindings to read values straight from UniFFI's buffer instead of copying them through `Data` one field at a time, decode strings in place, and write strings from their UTF-8 storage. The script fails if the generated code changes shape, catching UniFFI updates. Passing a record across the bridge now costs about a third of what it did, and sharing the largest Space the server accepts (1000 items) takes 0.45 to 0.55 ms versus 0.40 to 0.80 ms for the old Swift code (within run-to-run noise). Many-record calls are now about as fast as Swift was, and faster once the core does real work, as the sidebar tree shows.

UniFFI moves a `Vec<u8>` one byte at a time, taking about 1 ms per megabyte each way. Byte buffers cross as the core's `Bytes` instead, keeping UniFFI's buffer format so platforms still see their native byte type (`Data` in Swift) while copying the bytes in one block: a 5 MB download reaches the core in 0.26 ms instead of 4.7 ms. Sync request and response bodies, imported files, note images, captures, page icons, and extension packages use it.

Calls that read every tab in a window do not resend the full tab list each time. The model holds a `CoreTabList` (each tab's ID, sync ID, Space, section, folder, readiness, last use, page, and pinned page). Before each call, `CoreTabList.update(from:to:)` sends only the range between the matching ends of the old and new tab arrays, so closing a tab or changing a title sends one row or none. Comparing the arrays takes about 15 µs for 3,000 tabs; the first fill or a full reorder sends all rows (0.8 ms). The list stores rows on the heap, so inserting or removing one moves pointers only.

## Building

`script/rust_core.sh` finds cargo the way `script/build_sync_server.sh` does and installs a missing Rust target with
rustup. Install Rust with [rustup](https://rustup.rs); the script adds `aarch64-apple-darwin`, `aarch64-apple-ios` and
`aarch64-apple-ios-sim` itself.

- Xcode: every target with the `OpenArcCore` template in `project.yml` (the Mac app, the iOS app, both test bundles)
  runs the "Build Rust Core" phase, `script/rust_core.sh xcode`. It builds the release library for `PLATFORM_NAME`
  into `.build/rust-core/<platform>/libopenarc_core.a`, which `OPENARC_CORE_LDFLAGS` links, and rewrites the
  bindings when the Rust exports changed. Cargo runs without Xcode's environment, so an iOS `SDKROOT` does not reach
  the host's build scripts. Each checkout has its own cargo target directory, `.build/rust-core/target`.
- `script/rust_core.sh test` runs the Rust tests; `./build.sh test` runs the Swift tests that go through the core.
- `script/rust_core.sh check` fails when `Sources/Core/Generated` is stale.
- `script/rust_core.sh credits` rewrites the Rust crates section of `Sources/Browser/Resources/Credits.html` from
  `cargo tree` and the crates' license files. Run it after adding or updating a crate.

SwiftFormat skips `Sources/Core/Generated`.

## Adding to the core

1. Write the logic in `Core/openarc-core/src`, with Rust tests. Export what the apps call with
   `#[uniffi::export(name = "core_…")]` and name exported types `Core…`: the Swift bindings live in the app's module,
   so the prefix keeps them apart from the app's own names.
2. When the logic replaces Swift code, record the Swift answers first and check the Rust code against them, as
   `web-addresses.json` does.
3. Keep the Swift type's API and make it call the core, then run `./build.sh build` (it regenerates the bindings)
   and `./build.sh test`.
4. `script/rust_core.sh credits` when a crate was added.

## Next

Step 3 (Spaces, tabs, and folders) leaves these in Swift:

- **Tab titles (`Tab.displayTitle`, `pageTitle`)**: Every sidebar row reads a title on every draw, and a bridge call costs 0.37 µs compared to 0.12 µs in Swift. These will move once the sidebar snapshot fetches all titles in one call.
- **Undo session writes after a restore**: The core builds the restored tab, but sending a 3,000-tab session across the bridge costs about 1 ms each way.
- **Command availability (`isCommandBarActionAvailable`)**: Maps commands to flags the window computes from engine and window state, so it stays with that state.
- **Applying imported sidebars, copying folders, and deleting or exporting Spaces**: Ordered engine calls around rules already in the core (fallback Space, folder ties, index moves).

Step 6 moves the search index and the agent protocol next.
