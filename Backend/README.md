OpenArc sync backend is a Rust server (axum, tokio-postgres) on PostgreSQL 17. The checked-in [OpenAPI contract](openapi.yaml) is compiled into the binary and served at `/openapi.yaml` and, as JSON, at `/openapi.json`; `/docs` shows it in Swagger UI. Apply migrations before starting the server. Migration `005_sync_folders.sql` adds folders, tab membership and per-device v4 bootstrap state; `006_sync_expiry.sql` adds the recovery-aware v5 pull marker. `008_sync_boosts.sql` adds site boosts and the v6 pull marker; `011_sync_mobile_tabs.sql` adds mobile tabs and the v7 pull marker. `015_sync_folder_state.sql` adds whether a folder is open (`folders.is_expanded`, NULL until a client says); a pull's answer then lists `capabilities: ["folderState"]`, and only clients that read it send `isExpanded` ([folder sync](../docs/sync-folders.md#open-and-closed)). `009_shares.sql` adds shared links. `010_account_deletion.sql` keeps Sign in with Apple refresh tokens and pending revocations for [account deletion](../docs/account-deletion.md). Migration `012_refresh_tokens.sql` adds device refresh tokens (stored as SHA-256 hashes), issued when sign-in sends `issueRefreshToken: true` and traded at `POST /v1/auth/refresh` for a new access and refresh token; the replaced token keeps working until the new one is used, tokens unused for a year stop working, and devices signed in before refresh tokens can send their device ID and access token (even if expired up to a year ago) there once.

For local development, install Rust with rustup, copy `.env.example` to `.env` in `Backend` (read like Node's `dotenv`: no `$` expansion, set variables win), and configure an isolated database plus a local JWT secret. Run `cargo run -- migrate`, then `cargo run`. The default API port is 8080; `PORT=0` binds an ephemeral port and the startup line prints it. `cargo test` runs the unit and HTTP tests that need no database, including a check that mutation receipt digests match the ones the earlier TypeScript server stored (`tests/fixtures/push-digests.json`). With Docker, `docker compose up` builds the image; apply migrations with `docker compose run --rm api openarc-sync-server migrate`.

The server shares its protocol constants (push versions, placements, batch and body limits, expiry intervals, boost limits) with the apps through `Core/openarc-sync-protocol` ([Rust core](../docs/rust-core.md)). A build therefore needs that directory next to `Backend`: the image builds from the repository root (`docker build -f Backend/Dockerfile .`, which the root `.dockerignore` limits to the two directories), and a copy of the sources for a remote build carries both.

`DATABASE_URL` keeps node-postgres's meaning. `sslmode` values `prefer`, `require`, `verify-ca` and `verify-full`, and `ssl=true`, use TLS with verified certificates. `no-verify`, or `require` with `uselibpqcompat=true`, encrypts without verifying. `sslrootcert`, `sslcert` and `sslkey` are honored. `PGUSER`, `PGPASSWORD`, `PGHOST`, `PGPORT`, `PGDATABASE` and `PGSSLMODE` fill what the URL leaves out.

The repository's `script/test_local_sync.sh` builds the server, starts and removes its own disposable PostgreSQL container and runs the authenticated HTTP integration suite in `tests/` against the binary; it does not use the development database. The suite and the Swift HTTP fixture are TypeScript run with Node.js 26 (`npm ci` in `Backend` installs only their test dependencies) and talk to the server over HTTP alone.

The shared desktop/mobile Swift coordinator negotiates v4 after draining immutable v2/v3 work and completing a cursor-zero folder bootstrap. Legacy clients can keep using v2/v3 within the compatibility rules below. The backend also exposes conditional v5 expiry; shared Swift clients queue conditional requests and import recovery durably. Mobile scheduling requires an explicit local timing choice and starts Off. Synchronized desktop automatic expiry remains Off until native Archive restoration is available.

Apple identity verification accepts the configured `APPLE_CLIENT_ID`, or an explicit comma-separated `APPLE_CLIENT_IDS` allowlist. The list replaces the fallback and must contain the exact provisioned desktop/mobile client IDs; no mobile audience is added automatically. Entries are trimmed and deduplicated. Empty entries, wildcards, URLs and malformed identifiers fail startup. Apple issuer, signature and audience validation remain required. Cross-app Apple account grouping and device provisioning must be verified separately.

`script/test_shell_sync.sh` runs the desktop app's sync (the GPUI shell's session, storage and HTTP transport over the Rust core) against the server through the fixture, `script/test_swift_sync.sh` the Swift transport, coordinator and store the iOS apps use, on the Mac, and `script/test_mobile_sync.sh --ios-destination 'platform=iOS Simulator,id=SIMULATOR-UUID'` the mobile apps in the dedicated test host. The fixture's suite (`shell`, `desktop`, `mobile`) picks the scenarios; [sync protocol](../docs/sync-protocol.md#verification-against-the-server) lists them. Each runner creates an isolated localhost database and fixture identities; none proves a real Apple sign-in exchange.

The shell and Swift runners need Node.js 26, Docker and Rust on the Mac. Without them, `OPENARC_SYNC_TEST_SSH_HOST=HOST ./script/test_swift_sync.sh` (or `test_shell_sync.sh`) runs PostgreSQL, the server and the fixture on `HOST`, a Linux or macOS machine with Node.js 26, Docker and rsync (Rust is optional on Linux; the server then builds in the `rust:1-bullseye` image). It copies `Backend/` and `Core/openarc-sync-protocol/` to `~/.cache/openarc-sync-test/<checkout>` on the host, forwards the fixture's two loopback ports over ssh and removes the container when the run ends. `OPENARC_SYNC_TEST_ONLY="testName() otherTest()"` runs only those tests and skips the check that every scenario completed; for the shell's runner it is a Rust test name filter (`sync_http_tests::folders`).

| Protocol | Push body | Pull behavior |
| --- | --- | --- |
| Legacy v1 | `deviceID`, `changes` | Omit `protocolVersion`; Space/tab events only |
| v2 | `protocolVersion: 2`, `mutationID`, `deviceID`, `changes` | Same legacy pull |
| v3 | `protocolVersion: 3`, `mutationID`, `deviceID`, `operations` | Same legacy pull |
| v4 | `protocolVersion: 4`, `mutationID`, `deviceID`, `operations` | Explicit `protocolVersion: 4`; includes folders and tab membership |
| v5 | Same envelope with `protocolVersion: 5`; expiry operations only | Explicit `protocolVersion: 5`; cursor-zero recovery bootstrap after registration or older pull |
| v6 | Same envelope with `protocolVersion: 6`; boost operations only | Explicit `protocolVersion: 6`; adds boost events; cursor-zero bootstrap after registration or older pull |
| v7 | Same envelope with `protocolVersion: 7`; mobile tab operations only | Explicit `protocolVersion: 7`; adds mobile tab events; cursor-zero bootstrap after registration or older pull |

Every pull advertises `supportedPushVersions: [2, 3, 4, 5, 6, 7]`. See [boost sync](../docs/sync-boosts.md) for v6 and [mobile tab sync](../docs/sync-mobile-tabs.md) for v7. Legacy pull responses retain `protocolVersion: 2`; negotiated v4–v7 responses echo their read version. V1–v4, v6 and v7 requests allow at most 1,000 changes/operations (v7 at least one); v5 permits at most 100 expiry operations. Moves allow at most 1,000 unique items. Inflated JSON requests are limited to 8 MiB, including gzip; v5 ACKs are additionally bounded to 4 MiB.

V4 operations use these forms:

```json
{
  "protocolVersion": 4,
  "mutationID": "550e8400-e29b-41d4-a716-446655440001",
  "deviceID": "550e8400-e29b-41d4-a716-446655440002",
  "operations": [
    {
      "kind": "create",
      "entityType": "folder",
      "entityID": "research",
      "data": {
        "spaceID": "work",
        "parentFolderID": null,
        "title": "Research"
      }
    },
    {
      "kind": "move",
      "items": [{ "entityType": "tab", "entityID": "article" }],
      "destination": {
        "kind": "tabs",
        "spaceID": "work",
        "placement": "spacePinned",
        "pinnedFolderID": "research"
      },
      "before": null,
      "after": null
    },
    {
      "kind": "patch",
      "entityType": "folder",
      "entityID": "research",
      "fields": { "title": "Reading" }
    }
  ]
}
```

This example assumes a live `work` Space and `article` tab. Create supports `space`, `tab` and `folder`; clients omit rank. Folder create requires `spaceID`, nullable `parentFolderID` and `title`; `systemImageName` is optional and nullable. Tab create requires nullable `pinnedFolderID` in addition to the v3 fields. Only `spacePinned` tabs can have a folder. Expansion state remains local.

Patch changes metadata only. Absent fields remain unchanged; explicit null clears nullable metadata except `lastActivityAt`, which retains known activity. Folder patches accept title/icon, Space and tab patches keep their v3 fields. Location, parent, membership and rank cannot be patched. Delete takes `entityType` and `entityID`.

Move uses typed `items`, so folder and tab IDs cannot be confused. A Space move targets `{"kind":"spaces"}`. A tab/folder move targets `kind: "tabs"` with a Space, placement and required nullable `pinnedFolderID`; folders require pinned placement. Create and move accept typed nullable `before`/`after` anchors: after removing movers, use a live before anchor in the destination, otherwise a live after anchor, otherwise append. Survivors move as one block in request order. Missing IDs remain absent; deleted IDs remain tombstoned.

A folder move carries its current descendants, updates their Space on cross-Space moves, and orders mixed folder/tab siblings on the server. A group containing a folder and its descendant is rejected with `overlapping_items`; moving a folder into its subtree is rejected with `cycle`. Invalid destinations reject the whole operation without moving survivors. Folder deletion tombstones its current subtree and member tabs. Tabs or subfolders already moved elsewhere survive. Space deletion also deletes its folders and non-Favorite tabs. Global `app` Favorites survive deletion of their historical Space; explicit tab deletion remains terminal. Restoring a deleted item requires a new identity.

All operations in a request run in order under the account transaction lock. Each produces an outcome with `operationIndex`, `status` (`applied`, `deleted` or `rejected`) and an optional reason. Semantic rejection allows later operations to continue; a database error rolls back events, entity changes, tombstones and receipt together. Changed peers emit canonical full upserts. Pinning derives a home URL from the latest current URL, retains an existing pinned home, and clears it on unpinning.

Tab activity is nondecreasing across legacy/v2/v3/v4 writes: existing live tabs retain the maximum timestamp, and null or omission cannot erase a known value. New tabs with no activity remain null. Newly written tab-upsert events encode non-null activity in UTC with six fractional digits. ACK and pull may also echo historical events in their unchanged format. Stored receipts remain unchanged, and tombstones always dominate activity. See [monotonic tab activity](../docs/sync-protocol.md#monotonic-tab-activity).

Mutation receipts are permanent and shared across v2 through v7 by `(userID, mutationID)`. Identical parsed content returns the original receipt after retries, restart, later writes or device rotation. Content identity includes the protocol and ordered operations/changes, with canonical object keys; it excludes `deviceID`. Reusing the ID for different content or another protocol returns HTTP 409 with no writes. Push ACKs include `cursor`, `events`, protocol/mutation identity and, for v3 through v7, outcomes. A push cursor is a server high-water mark, **never a replacement for the pull cursor**.

The first v4 pull for a registered device must start at cursor 0. An attempt to start above zero returns HTTP 409 with message `Protocol 4 bootstrap requires cursor 0`. Any legacy pull resets that device's bootstrap marker, so a later upgrade must replay from zero again. Bootstrap state changes and the pull run under the same device transaction lock. Future clients must rebuild a v4 baseline through every page and preserve pending local intent separately; a legacy cursor has skipped folder history. Historical tab upserts without membership return `pinnedFolderID: null` in v4.

Legacy pulls exclude folder events in SQL before applying the page limit and strip `pinnedFolderID` from tab events. The cursor is the last visible event; an empty response leaves it unchanged, including a trailing sequence of folder-only events. Later visible events remain reachable. Legacy ACKs also omit folder events, including Space-delete cascades.

Compatibility guards preserve the folder tree:

- V3 patches and deletes retain membership and mixed sibling ranks. Creating or moving into a pinned Space with live folders returns `rejected` / `upgrade_required`. Explicit moves out to another placement or a folder-free Space remain allowed and clear incompatible membership.
- V2 snapshots cannot express structural intent. Existing tabs whose pinned source or target Space contains folders keep their current Space, placement, rank, folder membership and pinned home while accepting page metadata. New v2 pinned tabs append at the root with a server-assigned rank. Explicit deletes still apply.
- Previously stored receipts replay unchanged. These guards do not provide field-level conflict resolution for unrelated legacy full-snapshot metadata writes.

## Reporting a browser problem

`POST /v1/issues` accepts a message and an optional UTF-8 session log (up to 10 MiB) as multipart form fields `message` and `diagnostics`, and an optional address for a reply as `email`. The server fixes the attachment name to `OpenArc-session.log`. Clients without a log and older clients can still post JSON. SMTP sends it to `support@openarcbrowser.app`. You can send a report without signing in. The address becomes the message's `Reply-To` and its first line; the client cannot set recipients or other mail headers. A server older than this field refuses a report that has it, so deploy the server before the apps. The server stores no reports in PostgreSQL and returns 202 only after SMTP accepts the message. Each IP can send three reports per hour.

## Conditional expiry (v5)

`{kind:"expire", entityType:"tab", entityID, expectedServerSeq, inactiveForSeconds}` uses the exact latest canonical tab event and one of 43,200 / 86,400 / 259,200 / 604,800 / 2,592,000 seconds. Under the account lock the tab must still be temporary, its activity finite/known and old enough according to server time. Stale metadata, activity or placement rejects expiry and echoes the canonical state. A permanent tombstone remains terminal. Rejected UUIDs stay rejected on retry, even after time passes.

Accepted expiry writes `data.autoArchive` into the immutable delete event: server `archivedAt`, `sourceServerSeq` and the complete prior canonical tab payload. Deletion, recovery data, tombstone and receipt commit together; manual deletions do not gain recovery. If a full event cannot fit the bounded ACK, `response_limit` leaves that operation unapplied and omits the oversized echo. Preimages are never truncated. Rank gaps are retained so one expiry does not invalidate other captured candidates by renumbering peers.

V5 pull requires cursor 0 after registration or a legacy/v4 read on this server. It replays recovery that older clients may have discarded. It does not prove durable client application or absence of offline use. Updated Swift clients negotiate v5 reading and atomically import canonical recovery plus divergent local content, with durable receipts after Restore/Delete/Clear. Ordinary writes remain v4. A separate immutable v5 queue sends conditional expiry without optimistic deletion; rejection consumes only that intent. The opt-in mobile scheduler protects attached selections and revalidates never-attempted automatic batches before sending. Durable attempt metadata preserves exact retry after an ambiguous response. Desktop automatic expiry remains disabled for sync-bound profiles; never-bound mobile profiles use local Archive transactions. See [the full contract and verification limits](../docs/sync-expiry.md).

## Sign-in methods

Every sign-in method ends in an identity: a provider (`apple`, `google`, `github` or `email`) and the provider's stable subject. One account can have several. A new identity whose email the provider verified joins the account that already has that verified email; an unverified email never joins one. `GET /v1/auth/providers` lists the methods this server is configured for.

- Native Sign in with Apple (`POST /v1/auth/apple`) serves the iOS app. Apple does not offer it to Developer ID apps, so the Mac app signs in with Apple on the web instead.
- Web sign-in (Apple, Google, GitHub) runs in the app's web authentication session. The app opens `/v1/auth/web/{provider}/start?code_challenge=...` with a PKCE S256 challenge. The provider returns to `/v1/auth/{provider}/callback`, and the server redirects to `openarc-auth://callback?code=...`. The app then redeems that single-use code at `POST /v1/auth/web/exchange` with its verifier. Codes last five minutes; a wrong verifier leaves the code unused.
- Email codes: `POST /v1/auth/email/start` sends a six-digit code over SMTP, and `POST /v1/auth/email/verify` signs in. A code lasts ten minutes and allows five tries. Codes can be resent after a minute, at most five an hour per address.
- A signed-in account can add Apple, Google and GitHub and remove them (`/v1/account/identities`). The web flow starts with `link=1`; its callback only keeps the identity, and the code adds it at `POST /v1/account/identities` with the bearer token and the verifier, so a page opened by someone else cannot attach their sign-in. The email may differ. An identity or a verified email of another account answers 409: accounts are never merged. The account's email stays when the provider it came from goes, so a code always signs in; the last way in cannot be removed, which matters only for Hide My Email addresses.

`DELETE /v1/account` deletes the signed-in account and all its data and answers 204, also for an account already gone. With `OPENARC_APPLE_TEAM_ID`, `OPENARC_APPLE_KEY_ID` and `OPENARC_APPLE_PRIVATE_KEY` (a Sign in with Apple key), sign-in keeps Apple refresh tokens and deletion revokes them; see [account deletion](../docs/account-deletion.md).

Configuration, each method enabled only when set: `OPENARC_PUBLIC_BASE_URL` (the public API, required for web sign-in), optional `OPENARC_OAUTH_BASE_URL` (overrides just the registered provider callback origin during a domain migration), `OPENARC_APPLE_SERVICES_ID` (whose return URL is `{base}/v1/auth/apple/callback`), `OPENARC_GOOGLE_CLIENT_ID` and `OPENARC_GOOGLE_CLIENT_SECRET`, `OPENARC_GITHUB_CLIENT_ID` and `OPENARC_GITHUB_CLIENT_SECRET`, `OPENARC_SMTP_HOST` with `OPENARC_SMTP_PORT`, `OPENARC_SMTP_SECURITY` (`tls` or `starttls`; by default TLS on port 465 and STARTTLS otherwise, with port 587), `OPENARC_SMTP_USERNAME` and `OPENARC_SMTP_PASSWORD`, and `OPENARC_EMAIL_FROM` (default `OpenArc <support@openarcbrowser.app>`). Any provider's SMTP works, for example Resend, Brevo, Postmark, Amazon SES or Mailgun. The `OPENARC_*_URL` endpoint overrides, including `OPENARC_APPLE_TOKEN_URL` and `OPENARC_APPLE_REVOKE_URL`, exist for the integration tests, which stand in for the providers.

## Request limits and releases

Every request from one client takes a token from a bucket of 200 that refills at 10 a second; sign-in requests also take one from a bucket of 30 that refills at one every two seconds, and `POST /v1/auth/email/start` from one of 5 that refills over an hour. `POST /v1/usage`, the apps' [usage marks](../docs/usage-marks.md), takes one from a bucket of 60 that refills at one a minute. An empty bucket answers 429 with `Retry-After`. The client is the last address in `X-Forwarded-For`, which Caddy sets; IPv6 clients count by their /64. Requests without the header come from the host itself, since the port listens only on loopback, and are not limited.

Update checks and downloads read the GitHub release list at most once a minute and appcasts likewise; while GitHub fails, a list up to an hour old still answers. `/v1/releases/ios` has the version in the App Store, read from Apple's public lookup and cached the same way. `/downloads/{name}` and `/v1/releases/assets/{id}/{name}` answer 302, so release files never pass through the server; only files of the listed published releases download.

`OPENARC_RELEASES_URL` names a public S3-compatible bucket with the releases' files as `<tag>/<file>`, and `OPENARC_RELEASES_CDN_URL` the CDN in front of it (by default the bucket itself). The server lists the bucket with the releases, adds its files to the release of the same tag, reads the feeds from it and sends downloads to the CDN; no GitHub request is spent on them. A file only GitHub has answers with GitHub's short-lived signed URL, and without the setting all do. While the bucket does not answer, files GitHub has too come from there.

A proxy that serves clients who cannot reach the CDN sets `X-OpenArc-Relay` on their requests. The server then answers with `/files/<tag>/<file>` on the same host, which the proxy must stream from the bucket. The proxy has to remove the header from everyone else's requests.

## Shared links

A signed-in account can publish a Space, folder, quote, view-only Easel, Boost or Split View with `POST /v1/shares`. The owner lists links with `GET /v1/shares` and deletes one with `DELETE /v1/shares/{id}`. Anyone with the link can read the snapshot at `GET /v1/shares/{id}`. Republishing the same kind and `sourceID` in one account, or the same quote, updates the link in place. Collections accept HTTP and HTTPS URLs, PNG icons up to 12 KiB, eight folder levels and 1,000 items. Stored content is limited to 2 MiB per link, excluding Easel pictures. Each account can keep 1,000 links and publish 60 times per hour or 200 per day (429).

Use `GET /v1/shares?shareVersion=2` to include Easels and Boosts. For all six kinds, pass `shareVersion=3` or `shareVersion=2&includeSplits=true`. The second form also works on earlier servers, which return the five kinds they support. Pass each parameter once. Missing, repeated or unknown versions return only Spaces, folders and quotes.

Migration `014_share_splits.sql` adds Split Views. A snapshot stores two to four ordered HTTP or HTTPS pages without credentials, their titles if supplied, orientation, pane sizes and focus. The server keeps the group identifier private. Set `OPENARC_SHARE_PUBLISH_VERSION=3` to enable publishing and updating Split Views. The default `2` allows the five earlier kinds, and `1` allows only Spaces, folders and quotes. Restart the service after changing this setting. Disabled kinds return 503 on POST, while existing links remain readable, listable and deletable. With Docker Compose, run `docker compose up -d --no-deps --force-recreate api` after editing `.env` so the API container picks up the new value.

Both desktop interfaces replace local picture names and strip embedded private metadata before sending an Easel. They drop unsupported ICC profiles, so colors may change. Local exports keep the original names and image data.

Migration `013_share_easels_boosts.sql` adds Easel and Boost links. For Easel pictures, set `OPENARC_SHARES_S3_ENDPOINT`, `OPENARC_SHARES_S3_BUCKET`, `OPENARC_SHARES_S3_KEY_ID` and `OPENARC_SHARES_S3_SECRET` for a private S3-compatible bucket. Use HTTPS except on loopback. For DigitalOcean Spaces the server infers `fra1` from `https://fra1.digitaloceanspaces.com`. Set `OPENARC_SHARES_S3_REGION` to override it. Without storage, publishing an Easel with pictures returns 503. Easels allow 60 pictures, up to 1.5 MiB each and 5 MiB combined. An account can store up to 50 MiB of live pictures (413).

The server signs path-style requests with AWS Signature Version 4 and uploads only referenced pictures with a private ACL. PostgreSQL keeps each name, type, size and object key in `share_images`. The API streams pictures at `/s/{id}/images/{name}`, checks the length and sends `Cache-Control: no-store` for pictures, pages and shared JSON. Each client IP forwarded by Caddy can request 60 pictures in a burst and regains two requests a second.

The server reserves fresh keys in `share_object_deletions` before upload. The publish transaction clears these reservations on commit. After a rollback, keys become eligible for cleanup after two minutes. Replacing pictures or deleting a link or account queues old keys in the same transaction and wakes the cleanup worker. It also checks every ten minutes and retries failed deletions independently. Integration tests use an in-memory bucket that checks signatures and the private ACL (`tests/s3-stub.ts`).

The server renders Spaces, folders, Easels, Boosts and Split Views at `/s/{id}` and quotes at `/q/{id}`. The pages run no script, load no third-party content and carry `noindex`. The Add to OpenArc button opens `openarc://share/{id}` for importable content. Links use `OPENARC_SHARE_BASE_URL` (default `https://openarcbrowser.app`). The site's web server proxies both paths to the API.

```caddyfile
openarcbrowser.app {
  @shares path /s/* /q/*
  handle @shares {
    reverse_proxy 127.0.0.1:8080
  }
  # … the site's other routes
}
```
