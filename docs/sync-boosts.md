# Boost sync

Boosts (per-site CSS, JavaScript, zapped elements, a name and the editor's styling) are app-wide. They sync through the default profile's account, so every Mac signed in to that account shows the same boosts. Other profiles and incognito windows carry no boost sync of their own; which pages a boost applies to is decided elsewhere.

## Identity and conflicts

A boost's identity is `BrowserBoost.syncID`, a UUID made with the boost, not its host. Boosts saved before sync get one the first time the preferences load. Server deletions are permanent tombstones, so a boost made again for the same host after a delete takes a fresh identity.

- An upsert carries the whole boost, name and styling included, and replaces it. The last write the server commits wins; there is no field merge, so an upsert without a name or styling clears them.
- A delete is permanent. An upsert of a deleted boost is rejected with reason `deleted` and the tombstone; the device then drops its copy. An edit made offline does not bring a deleted boost back.
- A site may have several boosts, each with its own identity, so two devices that each make a boost for one host keep both (`BrowserSyncBoostState.entries`, ordered by host, then identity). An edit replaces only its own boost and a removal deletes only it. Turning sync on uploads local boosts beside the server's, each under its own identity. Versions before December 2026 kept one boost per host and, on their next edit of a host, delete its other boosts.

## Protocol version 6

Push carries boost operations only; Spaces, tabs and folders stay on v4.

```json
{
  "protocolVersion": 6,
  "mutationID": "550e8400-e29b-41d4-a716-446655440001",
  "deviceID": "550e8400-e29b-41d4-a716-446655440002",
  "operations": [
    { "kind": "upsert", "entityType": "boost", "entityID": "5C1D…", "data": {
      "host": "example.com", "isEnabled": true, "css": "body { margin: 0 }",
      "javaScript": "", "zappedSelectors": ["#cookie-banner"], "title": "Reader",
      "style": {
        "colors": { "tint": { "hue": 210.5, "saturation": 0.4, "secondaryHueOffset": 30 },
          "invertsLightness": true, "contrast": 1.2, "brightness": 0.9, "originalSaturation": 0 },
        "fontFamily": "Georgia", "textCase": "uppercase", "textZoom": 1.25 } } },
    { "kind": "delete", "entityType": "boost", "entityID": "9A0F…" }
  ]
}
```

Limits count UTF-16 code units: host 1–253, CSS and JavaScript up to 262,144 each, at most 1,000 zapped selectors of 1–4,096, title 1–1,024, font family 1–256. A boost over a limit stays on its Mac and is not queued.

`title` and `style` are optional and omitted, never null, when the boost has the default name or the site's own look; every field of `style` is optional too. `style.colors` needs `invertsLightness`, `contrast` and `brightness` (0–4) and `originalSaturation` (0–1); its optional `tint` has `hue` (0–360), `saturation` (0–1) and `secondaryHueOffset` (−360–360). `textCase` is `capitalize`, `uppercase` or `lowercase`; `textZoom` is 0.25–4. These bounds are wider than the editor's, so a later editor can widen its own ranges; the client moves any number outside them inside before queuing. The server rejects unknown fields, and the client reads `style` field by field, so a field it cannot read drops alone. Outcomes follow the shared receipt rules: `applied`, `deleted` for a repeated delete, `rejected` with `deleted` for an upsert of a tombstone.

A v6 pull returns everything a v5 pull does plus `boost` events (`{id, host, isEnabled, css, javaScript, zappedSelectors}` with `title` and `style` when set, or `{id}` for a delete). Older pulls never see boost events, which older clients could not read. Like v4 and v5, any older pull resets the device's v6 marker, and the first v6 pull must start at cursor 0 (`409 Protocol 6 bootstrap requires cursor 0` otherwise). Every pull advertises `supportedPushVersions: [2, 3, 4, 5, 6]`.

## Client

`BrowserSQLiteSessionStore` keeps the server's boosts in `browser_sync_boost_baseline`, apart from the tab baseline, and queues boost writes as protocol 6 rows in the same immutable FIFO outbox. `BrowserSyncBoostState` is that baseline with queued rows replayed on top. `boost_revision` changes with every baseline or queue change, and the coordinator tells its boost applier after a pull or acknowledgement that changed it.

The coordinator climbs one version at a time, as from v4 to v5, replaying from cursor zero each time, and commits only the newest read. The v6 bootstrap rebuilds the boost baseline from cursor zero, keeping known tombstones, and in the same transaction queues local boosts the server has not seen (`adoptionOperations`). A local boost for a host the server already has replaces that boost's content under the server's identity: enabling sync is the latest write.

`BrowserBoostSyncBridge` connects the store to `BrowserUserPreferencesStore.boosts`:

- Removals queue at once. Edits queue after two seconds without another edit, since the boost editor saves CSS while the user types and colors while they drag; quitting queues pending edits first.
- Before showing remote changes it queues pending edits, then replaces each host's boost with the synced one, name and styling included, keeping this Mac's order and appending new hosts. A local boost sync has not seen stays.
- At launch it queues boosts the store has never seen and shows the synced state. An edit lost in the two seconds before a crash is replaced by the synced boost.

Boost rows wait in the FIFO like other rows, so automatic expiry, which needs an empty queue, runs once they drain.

If a pull stops advertising v6 (a server rolled back behind a newer proxy, say), the client suspends boost sync and reads at v5 from the same cursor, so Spaces and tabs keep syncing. Queued boost rows stay in order and wait, as rows of any withdrawn version do. When v6 is offered again the boost baseline is rebuilt from cursor zero. A server that rejects v6 pulls outright stops sync for clients already on v6, as a server without v5 does for v5 clients.

## Server

Migration `008_sync_boosts.sql` adds the `boosts` table (the name in `title`, the styling as one `style` jsonb object of at most 8 KiB), the per-device `boost_sync_enabled` marker and `boost` to the event and tombstone entity types. `Backend/src/sync/boosts.rs` applies v6 operations under the account lock with the shared event log, tombstones and receipts.

## Security

A boost's JavaScript runs in every page of its site, so synced JavaScript never runs on a device by itself. A boost with JavaScript that arrives from sync, new on the device or with a script another device changed, shows off there (`CoreBoost.script_held`, kept in the device's stored boosts as `scriptHeld` and never synced) until the person turns it on there: in the Library, the site control center or the editor, whose edits turn a boost on. The same script coming back keeps a boost that is on here on. A boost without JavaScript (CSS, zapped elements, colors, fonts) applies as synced. The core decides it (`hold_new_script` in `boost_sync_merged`), so both interfaces and every system follow one rule.

A held boost is off on this device only: an edit made while it waits uploads the other devices' switch (`boost_sync_operations`), and it is not offered as a local boost to adopt (`core_boost_local_sync_entries`). Someone who can write to the account can still change CSS on the user's pages, which can restyle but runs no script.

## Sharing a Boost by link

Share Boost… (the editor's title menu, a Boost's Library menu) publishes the Boost on OpenArc's server as a shared link of kind `boost` (`POST /v1/shares`, `{"kind": "boost", "sourceID": <id>, "boost": <SyncBoostData>}`, written by the core's `core_boost_share_request`). Its page shows the site and what the Boost changes there, warns when it has JavaScript, and its Add to OpenArc button opens `openarc://share/<id>`. Adding reads `boost` from `GET /v1/shares/<id>` and makes a new Boost with its own identity, on (`core_boost_from_share`); one with JavaScript first asks Add Without JavaScript, Cancel or Add with JavaScript, and the first drops the script. Shuffle in the editor's title menu gives the Boost a random tint and another font from the editor's grid as one undo step (`core_boost_shuffled`).
