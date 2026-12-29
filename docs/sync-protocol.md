# Sync protocol

V2 and v3 share bearer authentication, account/device checks, permanent deletion tombstones, the event stream and durable mutation receipts. The server serializes account writes in one PostgreSQL transaction. Client timestamps do not determine structural or metadata conflict order; live-tab activity has the value-merge exception below. [V4](sync-folders.md) extends these foundations with folders and typed mixed ordering. [V6](sync-boosts.md) adds app-wide site boosts. [V7](sync-mobile-tabs.md) adds the tab list of phones and tablets.

## V3 operations

`POST /v1/sync/push` accepts `{ protocolVersion: 3, mutationID, deviceID, operations }`. A request has at most 1,000 operations and at most 8 MiB of inflated JSON, including gzip requests. New client batches count encoded item bytes with envelope headroom and cap each move at 1,000 IDs. An oversized individual operation rolls back local persistence and logs a storage error; visible recovery UI remains required. Existing immutable rows are never silently rewritten or discarded. The server applies operations in request order; validation or a database error rolls back the entire request. Semantic rejection applies to that operation and is included in its durable receipt.

| Kind | Identity and content | Effect |
| --- | --- | --- |
| `create` | `entityType`, `entityID`, `data`, optional `beforeID`/`afterID` | Create a fresh Space or tab. Data has no client rank. A live identity cannot be overwritten by create. |
| `patch` | `entityType`, `entityID`, `fields` | Change only named metadata. Missing fields stay unchanged; nullable fields accept explicit `null`, except that null activity cannot erase a known time. Rank, placement and Space membership are not patch fields. |
| `move` | `entityType`, ordered `entityIDs`, optional anchors; tabs also supply `destination: { spaceID, placement }` | Move surviving identities as a block, preserving their request order and current metadata. |
| `delete` | `entityType`, `entityID` | Permanently delete this identity. A Space cascades to its ordinary children; global Favorites survive. |

Lists are scoped independently: Spaces in the account; global `.app` Favorites; and each Space's `.spacePinned` and `.temporary` tabs. Folder hierarchy remains outside this version's synced contract. Favorite `spaceID` is historical selection context, not a lifetime parent or list key.

The server removes the moving IDs before resolving anchors. A live `beforeID` in the destination wins; otherwise a live `afterID` is used; otherwise the block appends. Deleted, missing or moved-away anchors never redirect the destination. Anchors inside the moving block are invalid. Canonical ranks are assigned within affected lists from current server rows. Rank updates emit current metadata, not a stale copy supplied by the client.

Missing or deleted ordinary destinations reject the move and preserve live source tabs. Deleted source IDs stay deleted; surviving members can move. Promotion to pinned initializes its home URL from the current canonical URL, movement of an already pinned tab retains its home URL, and leaving pinned clears it. Explicit home-URL edits use a patch.

Two patches to different fields commute. A patch and a move preserve each other's independent changes. Two changes to the same field or two moves of the same identity follow server commit order, except for the activity maximum below. This provides convergence to a valid server history; it does not promise identical order for conflicting moves delivered in different orders.

## Monotonic tab activity

For each live tab, the common v1/v2/v3/v4 SQL upsert stores the maximum of the known and incoming `lastActivityAt` instants. Older, equal, omitted or explicit-null activity cannot lower or erase a known value. A new tab with no known activity remains null. This is a deliberate exception to nullable metadata clearing. Other fields retain their existing conflict rules; an old activity value does not reject the whole operation or its independent title, URL or placement changes. Moves, peer-rank normalization and folder-subtree updates preserve the maximum too.

Newly written tab-upsert events publish the actual PostgreSQL result as UTC with six fractional digits. ACK and pull carry those events, but can also echo historical events in their unchanged format, including for a new rejected or no-op operation. Formatting occurs in SQL, avoiding JavaScript Date's loss of submillisecond precision. Request schemas remain UTC-only and accept their existing ISO 8601 precision; this change does not enable offset-form inputs. No-op activity writes may still create events and receipts under the existing mutation rules.

Tombstones dominate every activity value, including future timestamps. A late patch/upsert cannot resurrect a deleted identity; explicit restore uses a fresh ID. Existing request bytes, digests, historical events and stored receipts are never rewritten. Exact retry returns its original historical receipt even after newer activity or deletion, without another write. Previously regressed database values cannot be recovered from this rule alone; no historical repair or migration is claimed.

Updated Swift clients merge pending v2 full-record and v3/v4 patch activity by parsed instant. Thus a frozen older request cannot hide newer pulled activity while awaiting its ACK. Queue UUIDs, payload bytes and FIFO positions remain unchanged. The canonical baseline still accepts events by server sequence; it does not substitute a local maximum or reject an entire newer event because its activity is older. This preserves compatibility with historical events and older servers. The canonical guarantee requires the updated server; old installed client binaries are not repaired by a protocol-compatible server update.

Snapshot materialization reads fractional canonical times without millisecond truncation. When a whole-second value represents the same second as a more precise local value, it preserves that local fraction. A different canonical instant remains authoritative; arbitrary future local values do not permanently override the baseline. Null/invalid materialization retains the existing finite local fallback. Newly captured mobile activity still uses whole seconds.

Future timestamps are not capped and therefore conservatively delay expiry. Even this maximum cannot reveal activity a completely offline device has never reported. The [conditional expiry contract](sync-expiry.md) defines the reported-activity policy, server checks and mobile scheduling. Shared clients import recovery durably and send separate immutable conditional intents. Mobile Auto-Archive starts Off and requires an explicit timing choice; synchronized desktop expiry remains Off until native Archive restoration is available. Automatic batches are revalidated before their first attempt; durable attempted batches retain exact retry identity. Local attached-window protection and activity capture are documented in [mobile foundation](mobile-foundation.md#tab-activity-and-attached-windows). These merge rules are OpenArc policy.

## Receipts and pulls

A v3 receipt contains `protocolVersion`, `mutationID`, `cursor`, canonical `events`, and one `outcomes` item per operation: `{ operationIndex, status, reason? }`. Status is `applied`, `deleted` or `rejected`. Rejections and no-op results are terminal, replayable outcomes; they must not become an endlessly retried queue entry. Clients reconcile the returned canonical events before removing that mutation's local overlay.

Mutation IDs are unique within an account across both protocol versions. V3 digests include the version and immutable operations; v2 retains its original canonical changes digest for compatibility. Both exclude replaceable device identity. Exact retry returns the original stored response without applying the operation again. A different payload or protocol under that UUID returns conflict. Entity writes, events and receipt insertion commit together. Receipts and deletion history have no unsafe expiry.

ACK cursor is informational; it is not a pull cursor. Clients advance a pull cursor only after atomically applying all read events with their baseline. `POST /v1/sync/pull` retains `protocolVersion: 2` for existing readers and advertises `supportedPushVersions: [2, 3]`. Events remain full canonical entity snapshots or deletes, so a pull leaves out an event when its entity has a newer one: a device that joins reads one event for each entity and not the account's history. An entity that changes between two pages comes again on a later one. Folders keep every event, because an older one may alone say [whether the folder is open](sync-folders.md#open-and-closed).

## Capabilities

A push version is for a new kind of row. A new optional field of an existing record needs less: the server lists what it takes in `capabilities`, an array of names in every pull's answer beside `supportedPushVersions`, and a client sends such a field only to a server that listed it, because the request schemas refuse fields they do not know. A client ignores names it does not know, and a server from before capabilities lists none. Events may carry the field to every reader: clients decode events by key and skip the rest.

The service keeps what the last completed pull listed, as it keeps the push versions. A queued row with a field the server stopped listing must not stand at the head of the queue, where it would hold up every row behind it: the capability's own rules say how the row goes without the field. `folderState` is the first: [whether a folder is open](sync-folders.md#open-and-closed).

A server lists a capability only when it takes everything the capability names. For `folderState` that is `isExpanded`, `isExpandedIfUnset` and a folder patch without fields. The first two commits of this work (`take and carry whether a folder is open on the server`, `sync whether a folder is open`) listed `folderState` with a schema that refuses the last two: a client's offer of its state would get 400 at the head of its queue. They were never deployed. Deploy only a server that includes `take an empty folder patch and a state offered only to a folder without one`.

## Client transition

The coordinator negotiates push versions across every bootstrap page. An upgrade reads the history from cursor zero once, at the newest version the server offers without a gap, since only that read commits: a profile at version 2 whose legacy rows drained goes straight to version 7. A device joining an account therefore reads the log twice, at version 2 to join and at the newest version to bootstrap. Capability upgrade, remote baseline, projection and pull cursor commit in one SQLite transaction. New actions become v3 after successful discovery; failed discovery cannot partially enable them. Old-server responses without the additive capability field retain v2 behavior.

SQLite stores `protocol_version` per queue row and durable `new_mutation_version`. Migration preserves existing v2 UUIDs, positions and payload bytes. The sender and pending overlay reducer consume both formats in one FIFO. A lost ACK retries that exact mutation and version; a valid receipt applies canonical events and removes only the matching row. Rejected/no-op semantic outcomes are terminal. Wrong identity/version or incomplete outcomes retain the row. Unknown/already removed ACKs do not inject new events. A server downgrade retains v3 rows and retries after capability recovery; it never converts them to full snapshots or bypasses their FIFO position.

Local-only tombstones hide deleted objects after replay while retaining acknowledged canonical parents needed by earlier pending creates/moves. Authoritative server tombstones remain permanent from the start of replay. New v3 Space removal emits the parent delete and lets the server cascade through current membership. It does not infer explicit deletes for every child seen in the old snapshot, so a child moved away by another device survives. Explicit tab deletes remain terminal.

No account-wide write floor blocks older devices. An old v2 full upsert can still overwrite independent newer changes, and a frozen v2 parent-deletion batch may already contain explicit child deletes. Existing payloads retain those semantics; touched fields or parent-deletion intent cannot be safely recovered by guessing. V3 guarantees apply to new v3 intents after upgrade and queue drain.

## Joining an account

A profile joins when it stores account state for the first time. Until then its session is the device's own: binding the account queues every Space and tab as version 2 full records, and no row can go up, because a push needs the versions a stored pull advertised. `browser.sync.joinPending` in `browser_preferences` marks the wait. The binding sets it, and the first stored pull or bootstrap clears it in its transaction. A profile bound before the mark existed, or one that stored account state under an older version of the app (its cursor moved or its baseline has entities), joined then and is left as it is.

The first Space of every fresh profile has the identity `default-space`. Once any device deletes its own, the account holds that tombstone for good: an upsert of the Space gets the tombstone back, and the server deletes every tab sent into it. Without a rule the first pull hid the joining device's Space with its pinned tabs, folders and Today tabs, and the push made the server tombstone those tabs. The join (`sync::outbox::joined_session`, called by `store::sync_rows::join_account`) prevents that:

- A local Space whose identity the account deleted, with ordinary tabs or folders in it, takes a fresh identity. Its tabs, folders and Favorites name the new one, and it goes up as a new Space. The session and the queue are rewritten in the same transaction as the pull: the queue starts over from the renamed session.
- With nothing in it but Favorites the Space is dropped, as a remote deletion drops it. Its Favorites name the first Space left on the device, or else the account's first Space.
- A Space the account still has takes the local content, as before: the queued rows are untouched.
- Only Spaces are renamed. Tabs and folders get random identities on every device, imports included, so only a Space can meet another device's tombstone. A tab or folder tombstone stays final.
- Deletions made between the binding and the join never go up. They name the device's own entities, which the account never held, and one of those shares its identity with the account's first Space: sent, the deletion would delete that Space with every tab in it on every device. A queue with a deletion starts over from the session as it is, and the deletions noted in the baseline go with it.

Version 2 pulls carry no folder events, so the join reads Space and tab tombstones only. The renamed Space's folders stay local until the bootstrap adopts them (`sync::folders::adoption_operations`).

The service tells the app which Spaces changed identity (`CoreSyncHost::spaces_did_rename`) before it shows the joined session. Each window stays in its Space, and link rules and shortcuts set for a renamed Space follow it. A crash between the commit and that call leaves those settings on the old identity: the window then shows the first Space, a link rule for the old Space opens links as usual, and a custom shortcut is lost.

Before the join, the service keeps a restore point of the profile (`CoreSessionStore::keep_sync_join_restore_point`, the same dated copy launch takes, shown under Restore Data), once per store and only when the profile has a session of its own. A profile that cannot keep the copy (a full disk) joins without it: the rule above is what keeps the device's Spaces, and holding the join back would leave the device without sync for good. The restore point holds the whole profile database as it was before the join, the account's link and the join's mark included, so restoring it while signed in runs the join again: a Space the first join renamed comes back under one more identity beside the first, and tabs the account has since deleted go again at the next pull. It gives a session back as it was only offline or after signing out; the Archive holds single closed tabs and groups and cannot give back a session.

## Capture boundary

The model persists snapshots with an optional `BrowserSyncMoveIntent`. Sidebar drop, direct single/group moves, folder moves and folder creation carry the actual acted-on stable tab IDs in final sidebar order. SQLite resolves their destination and outside-group neighbor anchors from the normalized snapshot, then commits snapshot and immutable outbox rows together. It does not infer complementary moves for that action. Changed metadata, creates and deletes remain separate operations.

Thus dragging A after B emits a move of A even when moving B before A would produce the same local order. Concurrent conflicting moves follow server commit order; an unrelated remote metadata patch survives either order. Deleted/missing members are filtered, groups retain order across the 1,000-ID operation limit, and retry preserves the original IDs and bytes even after members or anchors disappear. Global Favorites share one rank list while retaining individual historical Space IDs. Identical snapshots are no-ops; folder-only changes may still carry a move of their actual members.

Snapshot-only callers retain longest-unchanged-subsequence inference for compatibility. Scoped projection renders global Favorites, then each Space's pinned and temporary lists; it never compares ranks across unrelated lists. V2 queues retain their old full-record behavior. Folder hierarchy and membership remain local-only; carrying folder descendants in a move does not sync the folder itself. Native gesture quality and live Chrome engine behavior require separate runtime verification.

The desktop app's window is the GPUI shell's. Its saves name the tabs and folders a drop moved (`Session::sync_moves`, `ProfileStorage::save_moved`) when nothing else changed place since the last save, and are compared as a whole otherwise ([session write recovery](session-recovery.md)).

## Verification against the server

Three suites run clients against the production server and PostgreSQL through `Backend/tests/swift-sync-fixture.ts`, a proxy that can lose or hold an answer after the server committed it. Each scenario has an account of its own with two devices, and each run must complete every scenario of its suite. `OPENARC_SYNC_TEST_SSH_HOST=HOST` runs the server and the fixture on a host with Docker.

| Suite | Runs | Scenarios |
| --- | --- | --- |
| `script/test_shell_sync.sh` | The desktop app's own path: the GPUI shell's `Session`, `ProfileStorage`, sync host and HTTP transport over the core's service and store (`Desktop/openarc-shell/src/sync_http_tests`) | 19 |
| `script/test_swift_sync.sh` | The Swift kit the iPhone and iPad apps sync with (`BrowserRemoteSyncClient`, `BrowserSyncService`, `BrowserSQLiteSessionStore`) over the same core, driven by saved sessions on the Mac (`BrowserSyncHTTPIntegrationTests`) | 19 |
| `script/test_mobile_sync.sh` | The mobile document, scenes and WebKit pages in the iOS test host ([mobile shared sync](mobile-shared-sync.md)) | 6 |

The shell's scenarios are the ones a window's edits drive. They ran through the AppKit interface's model in the Swift suite until that interface was removed:

| Scenario | What it holds |
| --- | --- |
| `explicit-local-first`, `explicit-remote-first` | A tab dragged within its Space against another device's move of it to another Space with a rename: one identity, the other device's title, the place of the later move, in either order |
| `persistence-retry` | A session that cannot be saved stops sync; the edits made meanwhile go up once it saves, the request is repeated unchanged after a lost answer, and a stale edit of the closed tab does not bring it back |
| `pending-parent-delete` | A Space deleted before the pages of the tabs another device put in it were loaded: the tab is gone everywhere, the Favorite stays |
| `pending-navigation` | A tab not loaded yet follows the other device's address without an echo; a navigation and a rename made here then win |
| `folder-roundtrip` | Folders a window makes, nests, renames and empties reach a second device and survive its restart |
| `folder-race` | An offline folder move carries the tabs it has then; its deletion spares the tab another device took out |
| `folder-lost-ack` | A folder rename with a lost answer goes out again unchanged after a restart: one event, one receipt |
| `folder-adoption-paged` | A profile moving to folders while a long history is read in pages: no half-read state shows, edits made meanwhile are kept |
| `folder-device-rotation` | The profile under a new device of the account reads the log from zero and sends the rename it owed once |
| `folder-pending-delete` | A folder deleted before its tabs' pages loaded cannot bring them back |
| `desktop-persistent-close` | Closing a pinned tab resets it to its page under the same identity; nothing is deleted or archived |
| `desktop-persistent-removal` | A removed pinned tab is deleted, and Undo brings it back under a new identity |
| `desktop-confirmed-close` | A closed Today tab goes to this device's Archive in the write that deletes it; a write that fails leaves the tab; Undo and Redo use new identities |
| `desktop-archive-restore` | A tab the account expired comes to both Archives and is restored once |
| `desktop-auto-archive` | The archiving setting expires an unused tab; its request survives Off and a restart |
| `desktop-local-auto-archive` | A profile without an account archives by itself; binding is refused while its saves fail; an archived tab never reaches the account |
| `join-deleted-space` | A joining device keeps its first Space after another device deleted its own ([Joining an account](#joining-an-account)); also in the Swift suite |
| `boosts` | Boosts made before the account carried any go up and show on the other device, a script off until turned on there; two devices' Boosts for one site stay; a deletion wins over a later edit and a copy that returns; a server without Boosts keeps tabs in sync |

The Swift suite keeps the scenarios a saved session drives: `offline-delete`, `lost-ack`, `edit-during-ack` and `global-favorite` (version 2), `semantic-move-first`, `semantic-patch-first`, `coordinator-move-first`, `coordinator-patch-first`, `coordinator-lost-ack`, `coordinator-delete-pending`, `coordinator-space-delete-move` and `explicit-group-replay` (version 3), `folder-activity-replay`, `folder-state` and `folder-state-rollback` (version 4), `expiry-recovery`, `expiry-queue` and `expiry-response-limit` (version 5), and `join-deleted-space`.

`folder-roundtrip` makes its empty folder without placing it before a tab: the shell's folder drag is covered by its session tests. Edits made while a save fails go up as one request, not one for each action. What a page of the Chrome engine does with a synced tab (loading it in the background, keeping its history through a move) is checked live, not here.
