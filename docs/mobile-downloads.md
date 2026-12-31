# Mobile Downloads

The mobile browser hands WebKit downloads to a coordinator owned by the logical profile. A UIKit Downloads list shows progress, Cancel, persistence errors and completed files with Save to Files, Save to Photos for images and videos, individual Delete and Clear Completed. Download files and metadata remain local; this feature adds no sync messages.

## WebKit handoff and page state

`BrowserWebKitEngine` handles explicit download actions, including generated `blob:`/`data:` files, and main-frame attachment or unsupported-MIME responses. Both navigation-to-download callbacks validate the captured runtime, navigation generation and profile coordinator before adopting the original `WKDownload`. Stale handoffs are cancelled. WebKit retains the request context; the app does not fetch the URL again. Existing navigation/UI delegates and TLS defaults remain in place. See Apple's [navigation response handoff](https://developer.apple.com/documentation/webkit/wknavigationdelegate/webview(_:navigationresponse:didbecome:)) and [WKDownloadDelegate](https://developer.apple.com/documentation/webkit/wkdownloaddelegate) contracts, also checked against the Xcode 26.6 SDK headers.

Link/form downloads retain the source document, runtime and browser history. A response converted into a download restores the last committed page state and suppresses the converted navigation's late callbacks. An address explicitly submitted by the user is already a logical navigation intent: it may journal the requested URL before conversion restores the final source URL. That path does not promise an unchanged outbox. Back, Forward and subsequent fragment navigation remain available on the same WebView. WebKit may finish the download before its provisional URL accessor returns to the source URL; the browser state, committed DOM and history stay on the source during that interval.

Generated downloads use a safe source-page URL when available. The coordinator also sanitizes the original-request fallback: only HTTP(S) URLs with a host or `about:blank` can become durable provenance. Blob tokens, data payloads and file URLs are never persisted as download provenance. This is a scheme restriction, not general redaction of HTTP URL queries.

A file from a private tab is saved without any source address. Its name stays in the manifest: the file is in the app's own folder, and only the list leads to it.

`BrowserMobileDownloadQuestions` holds the profile's windows and what they still ask. The window in front asks. One that disconnects or goes away answers no, and once every window is gone new transfers are refused.

## Profile lifetime and storage

The profile owns transfers independently of a tab, engine or mounted scene. Once adopted, a transfer can finish after its source tab or engine closes. This does not grant background execution or survival across process termination.

The disk actor assigns each download a UUID directory and a sanitized display filename, limited to 200 UTF-8 bytes. Equal filenames occupy different directories without overwriting one another; the app adds no numeric filename suffixes. WebKit receives a nonexistent destination inside an existing writable directory.

A finished transfer enters **Saving…** until its completed record is atomically written to `downloads.json`. Completed entries record the actual file size. The manifest is limited to 8 MiB. A commit failure keeps the file and a retryable pending completion in the running process; Retry repeats persistence without downloading again or duplicating the entry. Initial storage-load and cleanup failures also expose Retry.

Only committed completed records survive reopening. After validating the manifest, startup attempts to remove uncommitted UUID directories as interrupted transfers. Cleanup failures remain retryable without hiding valid completed downloads. Pending completion intent is not durable across a crash before manifest commit. A malformed manifest fails closed without deleting its files. Missing files or symlinks cannot be exported. Completed files have no automatic expiry in this slice.

## Individual deletion

A swipe deletes without a question. The coordinator sets the file aside (`asideIDs`): it leaves every window's list and Clear Completed, while its record and bytes stay. A toast in the sheet offers Undo for 4.5 seconds. When the toast goes without it, with its time, a newer toast or the sheet, the removal below runs; if that fails, the row comes back with the error. An app that ends before that keeps the file.

Delete is also in the context menu and among the accessibility actions, and asks. A native confirmation identifies the captured filename and explains that copies already saved to Files remain. Cancel makes no removal request. Confirm rechecks the original window, current entry UUID and profile-wide eligibility after the alert dismisses; row reordering or reuse cannot retarget it.

Eligibility follows durable membership. A completed record whose file is now missing can still be deleted, even though its row displays Failed. Active transfers, pending completion commits and files held by an export lease cannot be deleted. A stale or busy confirmation does not queue a future removal.

Removal atomically writes the remaining manifest before deleting the UUID directory. A manifest-write failure leaves both record and file unchanged. Retry retains the exact failed UUID in the running coordinator; newly completed downloads are unaffected. This pre-commit retry intent is not persisted across process termination, so reopening retains the original record until another explicit removal.

After the manifest commits, the row is removed in every observing window. A file-cleanup failure does not reverse that result: it becomes a cleanup backlog with Retry. Reopening reconstructs that backlog from UUID directories absent from the valid manifest. Published disk states carry actor-ordered revisions, so a late read or completion cannot restore an older list or cleanup state. These revisions coordinate the running process; they are not a new manifest version.

## Kinds

`BrowserMobileDownloadKindBar` narrows the list to one kind of file once it holds two. The core (`core_mobile_download_kind`) reads the kind from the name's ending, for Android too. Clear Completed then takes only the rows shown.

## Renaming

Rename in a finished row's menu asks for the name with the part before its ending selected. The core (`core_mobile_download_renamed`) makes what was typed a safe name, turns slashes into hyphens and gives back an ending the person left out, since the ending decides what opens the file. Nothing typed, or the same name, changes nothing.

On iOS the file first gets the new name beside the old one, then the manifest is written, then the old name goes, so an interruption never leaves a record without its file; the next rename removes what one left. A failed write changes nothing and the list says so, without Retry. A file held by an export lease or a pending removal is not renamed.

On Android the media store renames the file in the phone's Downloads folder and numbers a name another file has; the list shows the name it gave. Its address stays.

## Clear Completed

Clear Completed captures the current durable entry IDs before presenting its native confirmation. The message shows the captured count. Missing-file records are included; active transfers and completions not yet durably published are excluded. Downloads completed after capture survive, even if they finish before the user confirms. Cancel makes no mutation request.

The scope belongs to its originating coordinator. Confirmation revalidates its alert identity, window and active scene after dismissal. The model intersects the captured IDs with current durable entries. If any remaining member has an export lease, an active individual removal or a failed individual removal awaiting Retry, the whole Clear request returns busy without queuing deletion. Resolve that operation and explicitly start Clear Completed again. It never silently skips busy files.

An admitted batch reserves all its members before an asynchronous disk call or observer notification. The actor performs one manifest commit against its latest state, filtering only the captured IDs; it does not loop through individual removals. Later completions and unrelated individual operations remain usable. Repeating a successful scope is harmless because IDs are never reused.

A manifest failure preserves every batch record and file and retains that exact batch as one in-process Retry intent. Its members remain blocked against export and individual deletion until Retry succeeds. A second Clear is unavailable while that batch is active or failed. Retry from any observing window uses the same captured set, preserving later downloads. Failed batch intent does not survive termination; the original records do. After commit, cleanup uses the existing revisioned backlog and orphan reconstruction on reopen.

## UIKit ownership and export

The Downloads row of the page menu and a download's toast open the list in a sheet of its own; Settings pushes it. Rows use Dynamic Type and native controls: Cancel while downloading, no action while saving, Save to Files after durable completion, and explicit failed/cancelled states. Persistence Retry does not restart network transfers.

Save to Files captures the entry UUID and requesting window. The coordinator reserves a unique export token before asynchronous file validation, blocking Delete across all windows of that profile. Presentation then rechecks the entry, attempt identity, active scene and owner. A cancelled or stale acquisition releases its exact token, including when the requesting controller has gone away. An old or duplicate completion cannot release a newer export's token.

Export uses a real `UIDocumentPickerViewController(forExporting:asCopy:)` with `asCopy: true`. The picker strongly owns its lease and handles its own success, cancellation and adaptive-dismissal callbacks independently of the Downloads controller. Those callbacks finish the lease idempotently; picker deinitialization is the final cleanup path. Multiple pickers hold independent tokens, and Delete remains blocked until all tokens for that file finish. A failed removal also reserves the file against export until removal is retried. See Apple's [document picker API](https://developer.apple.com/documentation/uikit/uidocumentpickerviewcontroller).

A full-screen child can temporarily detach the list's view without ending its observation. Definite dismissal or deinitialization stops the list's observation and pending preparation, but does not finish a picker-owned lease. Coverage, scene inactivity and programmatic view disappearance are not treated as picker completion. Forced picker teardown eventually releases its lease through object destruction; this is not a documented guarantee that an external Files provider has finished copying.

## Files in a tab

HTML, plain text, PDF and image files open in a tab: a tap on a finished row, Open in its menu, or a file another app hands over (`CFBundleDocumentTypes` in `OpenArciOS-Info.plist`, `SceneDelegate`). A tap on a video opens the menu with Save to Photos and Save to Files (iOS 17.4 and later; Save to Files before). Any other type but a pass keeps Save to Files on the tap.

`BrowserMobileOpenedFiles` copies the file into the profile's `OpenedFiles/<uuid>/` folder, and the tab's address is `openarc-file://<uuid>/<name>`. The tab therefore comes back after a launch and without the original. A copy goes once neither a tab nor the Archive has it, and a private tab's goes with the tab. These tabs are not synced, and Pin, Copy Link, Reader Mode, Blocking and the desktop site are off for them; Share sends the file.

`BrowserMobileOpenedFileLoader` serves the scheme to WebKit. It answers only for the page's own file, so a script in one file reads neither another file nor a site. Text without a declared encoding that is valid UTF-8 is served as UTF-8. The HTTPS-only setting does not apply to the scheme. A download of a private page opens in a private tab.

[BrowserMobileOpenedFilesTests](../Tests/OpenArciOSTests/BrowserMobileOpenedFilesTests.swift) covers the copies, the addresses, cleanup and private tabs.

## Images and videos in Photos

The row's button of a finished image or video opens a menu with Save to Photos and Save to Files, and the row's long-press menu has both. `BrowserMobilePhotos` decides by the file's name: every image type ImageIO reads, and MP4, M4V, MOV and 3GP videos. SVG, WebM, MKV and AVI have Save to Files alone, since Photos does not take them.

The library gets a copy under the file's own name; the download stays in the list. The app asks for add-only access at the first save. After a no, the next try offers Settings. While the copy is made the row says "Saving…" and the export lease blocks Delete; then the row says "Saved to Photos" for as long as the list is open. The copy is not an `exportTask`: the system's question makes the scene inactive, and closing the list does not stop a copy that has begun. A file Photos refuses, such as a damaged video, is reported above the list.

Tests in [BrowserMobileDownloadsViewControllerTests](../Tests/OpenArciOSTests/BrowserMobileDownloadsViewControllerTests.swift) cover the types, the menu, the lease and every answer with a stand-in for the library; the copy itself is checked by hand in a simulator.

## Passes for Wallet

A `.pkpass` file or a `.pkpasses` archive, known by its MIME type or its name, is not asked about as a download. It downloads into the profile's folder, `BrowserMobileWallet` hands it to `PKPassLibrary.addPasses`, and the system's alert offers Add to Wallet, Review and Cancel; Review opens `PKAddPassesViewController`. The file and its entry go as soon as the alert has the pass.

A file Wallet cannot read (a wrong signature, an error page under the pass's type) gets the usual download question once it is here. So does a pass larger than 150 MB, before it downloads, and any pass on a device without Wallet. A response that gives no length is cancelled at the same limit.

A pass that is in Downloads already opens the same alert on a tap or with Add to Wallet in its menu. The Files app only previews a pass.

[BrowserMobileWalletTests](../Tests/OpenArciOSTests/BrowserMobileWalletTests.swift) covers names, types and archives, and `BrowserWebKitDownloadsTests` the transfer. No test holds a signed pass, so the alert is checked by hand in a simulator.

## Verification and remaining scope

The added tests target these contracts:

- [BrowserWebKitDownloadsTests](../Tests/OpenArciOSTests/BrowserWebKitDownloadsTests.swift): real WebKit and localhost transfers, exact bytes, redirects, cookie-authenticated POST bodies, generated files, source/history preservation, cancellation, truncation, engine lifetime and persistence retry.
- [BrowserMobileDownloadsTests](../Tests/OpenArciOSTests/BrowserMobileDownloadsTests.swift): disk reopening, filename isolation, provenance filtering, malformed manifests, interrupted-file cleanup and unsafe export rejection.
- [BrowserMobileDownloadsViewControllerTests](../Tests/OpenArciOSTests/BrowserMobileDownloadsViewControllerTests.swift) and [composition tests](../Tests/OpenArciOSTests/BrowserMobileDownloadCompositionTests.swift): native controls, picker configuration, profile ownership and late asynchronous presentation guards.
- [BrowserMobileDownloadRemovalIntegrationTests](../Tests/OpenArciOSTests/BrowserMobileDownloadRemovalIntegrationTests.swift): two controllers sharing a real coordinator, independent picker leases, retained picker after list destruction, durable removal/reopen and Retry from another window. [Deletion storage tests](../Tests/OpenArciOSTests/BrowserMobileDownloadDeletionTests.swift) and UIKit tests also cover manifest/cleanup failure, late-state publication, captured confirmation IDs, Cancel, busy rows and missing-file removal.
- [BrowserMobileDownloadClearTests](../Tests/OpenArciOSTests/BrowserMobileDownloadClearTests.swift) checks one-write batch atomicity, reservation, exact Retry, stale reads and cleanup recovery. [Clear UIKit tests](../Tests/OpenArciOSTests/BrowserMobileDownloadClearViewControllerTests.swift) cover captured count/IDs, cancellation, native presentation guards, deferred task admission and compact controls. The composed removal suite also checks cross-window Clear/Retry; the real WK suite checks a transfer completing before or after Clear.

The original download/export slice passed root and mobile Build/Test gates on 2026-10-03 with Xcode 26.6: each full iPhone/iPad suite passed 204 declarations / 228 runs, with five opt-in HTTP skips. The subsequent deletion slice passed mobile Build and the full iPhone/iPad suites: 218 declarations / 246 runs, five opt-in HTTP skips and zero failures per device.

Hosted tests inspect real picker configuration, invoke its native delegate callbacks and present/dismiss a real full-screen covering controller. Confirmation tests verify the presented alert and call the same production callback installed on its native action. They do not operate the physical Files UI or establish provider-copy completion after forced teardown. Simulated notifications and multiple windows in the test host's scene do not prove real OS multi-scene or background-delivery behavior.

Clear Completed passed root and mobile Build/Test gates with 235 declarations / 270 runs and five opt-in HTTP skips on each simulator.

Active-transfer restart/resume, guaranteed background delivery, redownload and custom download authentication remain follow-ups. Real Files-provider interaction and device lifecycle behavior need separate verification.
