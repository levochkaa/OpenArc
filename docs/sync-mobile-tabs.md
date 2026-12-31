# Mobile tab sync

Each phone or tablet keeps its own open tabs, separate from desktop Spaces. Windows on one device share the list. Other phones and tablets never open, navigate or close those tabs. Computers read each device’s list and can open a copy of a page.

## Identity and conflicts

Each installation stores a random UUID outside the backed-up profile. The local tab ID stays stable across upgrades and scene restores. On the wire, `sync::mobile_tabs::devices` uses `m1:<installation UUID>:<hardware model>:<base64url SHA-256 of local ID>`. The hash bounds the length. A generation suffix skips identities tombstoned by older clients. The model supplies a display label only. Two phones of the same model have separate UUIDs. Server deletions are permanent tombstones, so a page opened again after its tab was closed takes a fresh identity.

- An upsert carries the whole tab and replaces it: URL, title and `createdAt`. The last write the server commits wins; there is no field merge, so an upsert without a title clears it.
- `lastActivityAt` is the one exception. The server keeps the maximum of the stored and the incoming instant, as it does for desktop tabs ([monotonic tab activity](sync-protocol.md#monotonic-tab-activity)). An older or omitted value never lowers or erases a known one.
- A delete is permanent. An upsert of a deleted identity is rejected with reason `deleted` and the tombstone.
- Mobile tabs and desktop tabs are separate entities: the same ID in both names two records.

## Protocol version 7

Push carries mobile tab operations only, 1 to 1,000 per request; Spaces, tabs and folders stay on v4, boosts on v6.

```json
{
  "protocolVersion": 7,
  "mutationID": "550e8400-e29b-41d4-a716-446655440001",
  "deviceID": "550e8400-e29b-41d4-a716-446655440002",
  "operations": [
    { "kind": "upsert", "entityType": "mobileTab", "entityID": "7B2E…", "data": {
      "urlString": "https://example.com/", "title": "Example",
      "createdAt": "2026-11-27T10:00:00Z", "lastActivityAt": "2026-11-27T10:05:00.123Z" } },
    { "kind": "delete", "entityType": "mobileTab", "entityID": "9A0F…" }
  ]
}
```

Limits count UTF-16 code units: entity ID 1–200, URL 1–8,192, title 1–1,024. `createdAt` is required; `title` and `lastActivityAt` are optional and omitted, never null. Date-times are UTC only (`Z`), with the precision desktop tabs accept. The server rejects unknown fields. Outcomes follow the shared receipt rules: `applied`, `deleted` for a repeated delete, `rejected` with `deleted` for an upsert of a tombstone. An exact retry returns the original receipt.

A v7 pull returns everything a v6 pull does plus `mobileTab` events: `{id, urlString, createdAt}` with `lastActivityAt` and `title` when set, or `{id}` for a delete. `createdAt` and `lastActivityAt` are the stored values as UTC with six fractional digits. Older pulls never see mobile tab events. Like v4, v5 and v6, any older pull resets the device's v7 marker, and the first v7 pull must start at cursor 0 (`409 Protocol 7 bootstrap requires cursor 0` otherwise). Every pull advertises `supportedPushVersions: [2, 3, 4, 5, 6, 7]`.

## Client

`BrowserSQLiteSessionStore` keeps three things apart from the Spaces: the device's own list in `browser_mobile_tabs`, the server's mobile tabs in `browser_sync_mobile_tab_baseline`, and mobile tab writes as protocol 7 rows in the same immutable FIFO outbox. `BrowserSyncMobileTabState` is that baseline with queued rows replayed on top, activity kept at its maximum. `mobile_tab_revision` changes with every baseline or queue change, and the coordinator tells its `BrowserSyncMobileTabApplying` applier after a pull or acknowledgement that changed it.

The coordinator reads the history from cursor zero once, at the newest version the server offers without a gap ([sync protocol](sync-protocol.md#client-transition)), and commits that read. The v7 bootstrap also does the v6 boost bootstrap, rebuilds the mobile tab baseline from cursor zero keeping known tombstones, and in the same transaction queues local tabs the server has not seen. A blank tab (`about:blank`) never syncs: it stays on its device until it opens a page. If a pull stops advertising v7, the client suspends mobile tab sync and reads at v6 from the same cursor; queued v7 rows wait in order, and the next v7 offer rebuilds the baseline from cursor zero. Before sync starts, or with a server without v7, the list saves locally and nothing queues.

### Phones and tablets

`BrowserMobileProfileDocument.mobileTabs` is the device's list, the oldest first; each scene's `BrowserMobileWorkspace` shows those tabs, plus its own private tabs, with WebKit runtimes of its own. The document is the applier:

- Creating a tab, a new URL, a page title and selection activity save the list at once and queue a whole-record upsert after one second without another change, since a loading page changes its URL and title several times. A scene going inactive queues pending changes first.
- Closing a tab queues its delete in the same transaction as the list and a local Archive entry; `window.close()` closes without an entry. Restoring an Archive entry opens a new mobile tab with a fresh ID.
- On startup and after sync, compare the local list against this installation’s published entries, including pending writes. Queue missing or changed records and remove closed ones. Leave other installations alone. Private and blank tabs stay local.
- On upgrade, keep the previously shared tabs already saved on this device. Each device starts with its own copy. Ignore device-scoped rows imported by older versions. An old client still reads all v7 records into one list, so update all mobile devices together.

The Space snapshot still syncs on v4 and feeds the Spaces sheet. Tapping a Space tab opens its address as a mobile tab, or selects the mobile tab already showing it; the Space keeps its tab. Pin to Space in the page menu adds the page to a Space as a pinned tab and leaves the mobile tab; Pin Tab there and in the tab switcher only sorts this device's tabs and does not sync. A fresh mobile profile creates no Space. Updating from a version that showed Space tabs starts the mobile list empty, with one blank tab.

### Computers

The desktop shell keeps a feed for the primary profile's signed-in account. It clears the cache when the account session changes and checks ownership before reading the replacement. If the server stops offering v7, the sync service notifies the shell as soon as the suspension is stored, even if the next pull fails. Private windows and other profiles do not receive the feed. A menu action checks the destination and the current feed again before opening a tab.

Library › Mobile shows one section per device. The most recently used tabs appear first within each section. Device selects one list. The Archive menu and command bar also open a copy of a page. AppKit and GPUI use the same feed.

Until the first device publishes, computers show the legacy shared list. Once a device-scoped entry exists, even a tombstone, the feed hides legacy rows to avoid duplicates and stale tabs. A device still running the old version needs to upgrade before its own list appears.

## Server

Migration `011_sync_mobile_tabs.sql` adds the `mobile_tabs` table, the per-device `mobile_tab_sync_enabled` marker and `mobileTab` to the event and tombstone entity types. `Backend/src/sync/mobile_tabs.rs` applies v7 operations under the account lock with the shared event log, tombstones and receipts. The upsert stores `GREATEST` of the stored and incoming activity and formats both instants in SQL. Deleting the account removes its mobile tabs with the rest of its rows.
