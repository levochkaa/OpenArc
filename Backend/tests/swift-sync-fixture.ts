import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { once } from "node:events";
import { writeFile } from "node:fs/promises";
import { createServer, request, type IncomingMessage, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { brotliDecompressSync, gunzipSync, inflateSync } from "node:zlib";
import pg from "pg";
import { issueAccessToken, migrate, startSyncServer } from "./sync-server.js";

// This driver is test-only. Authentication, device registration, migrations and
// every sync request use the production server. Fault controls live separately.
const [fixturePath, reportPath] = process.argv.slice(2);
assert.ok(fixturePath && reportPath, "Expected fixture and completion-report paths");
const suite = process.env.OPENARC_SYNC_FIXTURE_SUITE ?? "desktop";
assert.ok(suite === "desktop" || suite === "mobile" || suite === "shell", "Unknown sync fixture suite");
const databaseURL = new URL(process.env.OPENARC_SYNC_TEST_DATABASE_URL ?? "");
assert.ok(["127.0.0.1", "localhost", "[::1]"].includes(databaseURL.hostname));
assert.match(databaseURL.pathname, /^\/openarc_sync_test_[a-z0-9_]+$/);
const pool = new pg.Pool({ connectionString: databaseURL.toString(), max: 10 });
const schema = await pool.query("SELECT to_regclass('public.app_users') AS table_name");
assert.equal(schema.rows[0].table_name, null, "Swift HTTP tests require a fresh empty database");
await migrate(databaseURL.toString());
const server = await startSyncServer(databaseURL.toString());
const upstream = server.url;
const controlToken = randomUUID();

type Mode = "drop" | "hold";
type Attempt = {
  deviceID: string; mutationID: string; protocolVersion: number; digest: string; compressed: boolean; status: number;
  outcomeStatuses?: string[]; outcomeReasons?: string[]; hasAutoArchive?: boolean;
};
type ObservedPull = {
  deviceID: string; protocolVersion: number; cursor: number; status: number;
  eventCount?: number; responseCursor?: number;
};
type ExpiryAttempt = {
  deviceID: string; mutationID: string; digest: string; status: number;
  response: { outcomes?: { status: string }[]; events?: { data?: { autoArchive?: unknown } }[] };
};
type HeldResponse = { response: ServerResponse; status: number; headers: IncomingMessage["headers"]; data: Buffer };
const modes = new Map<string, Mode>();
const held = new Map<string, HeldResponse>();
const pullModes = new Map<string, { cursor: number; protocolVersion: number }>();
const heldPulls = new Map<string, HeldResponse>();
const attempts: Attempt[] = [];
const observedPulls: ObservedPull[] = [];
const expiryAttempts: ExpiryAttempt[] = [];
const completed = new Set<string>();
const legacyScenarios = new Set(["offline-delete", "lost-ack", "edit-during-ack", "global-favorite"]);
const legacyAuthorizations = new Set<string>();
const semanticAuthorizations = new Set<string>();
const capabilityOverrides = new Map<string, number[]>();
const adoptionScenario = "folder-adoption-paged";
const expiryScenario = "expiry-recovery";
const expiryQueueScenario = "expiry-queue";
const expiryLimitScenario = "expiry-response-limit";
const desktopArchiveScenario = "desktop-archive-restore";
const desktopAutomaticScenario = "desktop-auto-archive";
const desktopConfirmedCloseScenario = "desktop-confirmed-close";
const desktopLocalAutomaticScenario = "desktop-local-auto-archive";
const desktopPersistentCloseScenario = "desktop-persistent-close";
const desktopPersistentRemovalScenario = "desktop-persistent-removal";
const joinScenario = "join-deleted-space";
const folderStateScenario = "folder-state";
const folderStateRollbackScenario = "folder-state-rollback";
const boostScenario = "boosts";
// Accounts whose server is "rolled back" to one from before folder state: its pulls list no capabilities
// and its schema refuses a push that names a folder's state. Everything else reaches the real server.
const withoutFolderState = new Set<string>();
const folderScenarios = new Set([
  "folder-roundtrip", "folder-race", "folder-lost-ack", adoptionScenario,
  "folder-device-rotation", "folder-pending-delete", "folder-activity-replay"
]);
const mobileAutomaticScenario = "mobile-v5-automatic-archive";
const mobileTabsScenario = "mobile-v7-tabs";
const mobileScenarios = new Set([
  "mobile-v4-roundtrip", "mobile-v4-recovery", "mobile-v4-group-replay", "mobile-v4-cross-space",
  mobileAutomaticScenario, mobileTabsScenario
]);
// The Swift transport, coordinator and store, driven by saved sessions (script/test_swift_sync.sh).
const desktopScenarios = [
  ...legacyScenarios, "semantic-move-first", "semantic-patch-first",
  "coordinator-move-first", "coordinator-patch-first", "coordinator-lost-ack", "coordinator-delete-pending",
  "coordinator-space-delete-move", "explicit-group-replay", "folder-activity-replay",
  expiryScenario, expiryQueueScenario, expiryLimitScenario, joinScenario, folderStateScenario,
  folderStateRollbackScenario
];
// The desktop app's own path: the GPUI shell's session, storage, host and transport over the core's service
// (script/test_shell_sync.sh). The scenarios a window's edits drive.
const shellScenarios = [
  "explicit-local-first", "explicit-remote-first", "persistence-retry", "pending-parent-delete",
  "pending-navigation", "folder-roundtrip", "folder-race", "folder-lost-ack", adoptionScenario,
  "folder-device-rotation", "folder-pending-delete", desktopArchiveScenario, desktopAutomaticScenario,
  desktopConfirmedCloseScenario, desktopLocalAutomaticScenario, desktopPersistentCloseScenario,
  desktopPersistentRemovalScenario, joinScenario, boostScenario
];
const scenarios = suite === "mobile" ? [...mobileScenarios] : suite === "shell" ? shellScenarios : desktopScenarios;

async function body(message: IncomingMessage): Promise<Buffer> {
  const chunks: Buffer[] = [];
  for await (const chunk of message) chunks.push(Buffer.from(chunk));
  return Buffer.concat(chunks);
}

// Decode a copy for assertions. Forward the original bytes and encoding to the
// client, including Brotli and deflate negotiated by the Linux HTTP stack.
function observedResponse(data: Buffer, encoding: string | undefined): unknown {
  switch (encoding) {
    case undefined:
    case "identity": return JSON.parse(data.toString());
    case "gzip": return JSON.parse(gunzipSync(data).toString());
    case "br": return JSON.parse(brotliDecompressSync(data).toString());
    case "deflate": return JSON.parse(inflateSync(data).toString());
    default: throw new Error(`Unexpected sync response encoding: ${encoding}`);
  }
}

function canonical(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonical);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).sort(([a], [b]) => a.localeCompare(b))
      .map(([key, entry]) => [key, canonical(entry)]));
  }
  return value;
}

function sendHeld(value: HeldResponse): void {
  value.response.writeHead(value.status, value.headers);
  value.response.end(value.data);
}

const proxy = createServer((incoming, outgoing) => {
  void (async () => {
    const path = new URL(incoming.url ?? "/", upstream).pathname;
    if (suite === "mobile" && incoming.method === "GET"
      && ["/mobile-test-page", "/mobile-test-second"].includes(path)) {
      outgoing.writeHead(200, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" });
      outgoing.end(path === "/mobile-test-page"
        ? "<!doctype html><html><head><title>Mobile sync fixture</title></head><body>Mobile sync fixture page<a id='next' href='/mobile-test-second'>Next page</a></body></html>"
        : "<!doctype html><html><head><title>Mobile sync second</title></head><body>Mobile sync second page</body></html>");
      return;
    }
    const bytes = await body(incoming);
    const compressed = incoming.headers["content-encoding"] === "gzip";
    const authorization = incoming.headers.authorization ?? "";
    const push = path === "/v1/sync/push"
      ? JSON.parse((compressed ? gunzipSync(bytes) : bytes).toString()) as {
        deviceID: string; mutationID: string; protocolVersion?: number; changes?: unknown[]; operations?: unknown[];
      } : undefined;
    const pull = path === "/v1/sync/pull"
      ? JSON.parse((compressed ? gunzipSync(bytes) : bytes).toString()) as {
        deviceID: string; protocolVersion?: number; cursor: number;
      } : undefined;
    const legacyPull = !!pull && legacyAuthorizations.has(authorization);
    const semanticPull = !!pull && semanticAuthorizations.has(authorization);
    const capabilityOverride = pull ? capabilityOverrides.get(authorization) : undefined;
    const stateless = withoutFolderState.has(authorization);
    if (push && stateless && (push.operations ?? []).some((operation) => {
      const { data, fields } = operation as { data?: Record<string, unknown>; fields?: Record<string, unknown> };
      return data?.isExpanded !== undefined || fields?.isExpanded !== undefined || fields?.isExpandedIfUnset !== undefined;
    })) {
      // The older server's strict schema answers before anything is read or written.
      attempts.push({
        deviceID: push.deviceID, mutationID: push.mutationID, protocolVersion: push.protocolVersion ?? 1,
        digest: createHash("sha256").update(JSON.stringify(canonical({
          protocolVersion: push.protocolVersion, changes: push.changes, operations: push.operations
        }))).digest("hex"),
        compressed, status: 400
      });
      outgoing.writeHead(400, { "content-type": "application/json" });
      outgoing.end(JSON.stringify({ statusCode: 400, message: "Unrecognized key(s) in object", error: "Bad Request" }));
      return;
    }
    const headers = { ...incoming.headers, host: new URL(upstream).host };
    if (pull && stateless) headers["accept-encoding"] = "identity";
    // Only the capability shim needs plaintext; other accounts retain real
    // production response compression negotiated by URLSession.
    if (legacyPull || semanticPull || capabilityOverride) headers["accept-encoding"] = "identity";
    const forwarded = request(new URL(incoming.url ?? "/", upstream), {
      method: incoming.method, headers, timeout: 15_000
    });
    forwarded.on("timeout", () => forwarded.destroy(new Error("Fixture upstream timeout")));
    forwarded.on("error", (error) => outgoing.destroy(error));
    forwarded.end(bytes);
    const [received] = await once(forwarded, "response") as [IncomingMessage];
    let data = await body(received);
    const responseHeaders = { ...received.headers };
    const status = received.statusCode ?? 502;
    if ((legacyPull || semanticPull || capabilityOverride) && status >= 200 && status < 300) {
      // Keep the original v2 durability cases exercising an older server's
      // capability response. All writes still reach the unchanged production API.
      const result = JSON.parse(data.toString()) as { supportedPushVersions?: number[] };
      if (capabilityOverride) result.supportedPushVersions = capabilityOverride;
      else if (legacyPull) delete result.supportedPushVersions;
      else result.supportedPushVersions = [2, 3];
      data = Buffer.from(JSON.stringify(result));
      delete responseHeaders["transfer-encoding"];
      responseHeaders["content-length"] = String(data.length);
    }
    if (pull && stateless && status >= 200 && status < 300) {
      const result = JSON.parse(data.toString()) as { capabilities?: string[] };
      delete result.capabilities;
      data = Buffer.from(JSON.stringify(result));
      delete responseHeaders["transfer-encoding"];
      responseHeaders["content-length"] = String(data.length);
    }
    if (pull) {
      const observation: ObservedPull = {
        deviceID: pull.deviceID, protocolVersion: pull.protocolVersion ?? 2, cursor: pull.cursor, status
      };
      if (status >= 200 && status < 300) {
        const decoded = observedResponse(data, responseHeaders["content-encoding"]) as {
          events: unknown[]; cursor: number;
        };
        observation.eventCount = decoded.events.length;
        observation.responseCursor = decoded.cursor;
      }
      observedPulls.push(observation);
    }
    if (push) {
      // Include v4 tombstone replays in the recorded outcome evidence.
      const result = (push.protocolVersion === 4 || push.protocolVersion === 5) && status >= 200 && status < 300
        ? observedResponse(data, responseHeaders["content-encoding"]) as {
          outcomes: { status: string; reason?: string }[]; events: { data?: { autoArchive?: unknown } }[];
        } : undefined;
      attempts.push({
        deviceID: push.deviceID, mutationID: push.mutationID,
        protocolVersion: push.protocolVersion ?? 1,
        digest: createHash("sha256").update(JSON.stringify(canonical({
          protocolVersion: push.protocolVersion, changes: push.changes, operations: push.operations
        }))).digest("hex"),
        compressed, status,
        ...(result ? {
          outcomeStatuses: result.outcomes.map((outcome) => outcome.status),
          outcomeReasons: result.outcomes.flatMap((outcome) => outcome.reason ? [outcome.reason] : []),
          hasAutoArchive: result.events.some((event) => !!event.data?.autoArchive)
        } : {})
      });
    }
    const mode = push ? modes.get(push.deviceID) : undefined;
    if (push && status >= 200 && status < 300 && mode === "drop") {
      // The entire upstream response was received: its transaction has committed.
      outgoing.destroy();
    } else if (push && status >= 200 && status < 300 && mode === "hold") {
      modes.delete(push.deviceID);
      assert.ok(!held.has(push.deviceID), "Only one ACK may be held per device");
      held.set(push.deviceID, { response: outgoing, status, headers: responseHeaders, data });
    } else if (pull && status >= 200 && status < 300
      && pullModes.get(pull.deviceID)?.protocolVersion === pull.protocolVersion
      && pullModes.get(pull.deviceID)?.cursor === pull.cursor) {
      // Hold after the real response completes, including the device bootstrap
      // transaction. The client has not received or persisted this page yet.
      pullModes.delete(pull.deviceID);
      assert.ok(!heldPulls.has(pull.deviceID), "Only one pull may be held per device");
      heldPulls.set(pull.deviceID, { response: outgoing, status, headers: responseHeaders, data });
    } else {
      outgoing.writeHead(status, responseHeaders);
      outgoing.end(data);
    }
  })().catch((error: unknown) => {
    console.error(error);
    outgoing.destroy(error instanceof Error ? error : undefined);
  });
});
proxy.listen(0, "127.0.0.1");
await once(proxy, "listening");
const baseURL = `http://127.0.0.1:${(proxy.address() as AddressInfo).port}`;

type Device = { deviceID: string; userID: string; accessToken: string };
type Account = { scenario: string; userID: string; devices: Device[] };
const accounts: Account[] = [];

async function registerDevice(userID: string, accessToken: string, name: string): Promise<Device> {
  const response = await fetch(new URL("/v1/devices", baseURL), {
    method: "POST", headers: { authorization: `Bearer ${accessToken}`, "content-type": "application/json" },
    body: JSON.stringify({ name, platform: "Swift HTTP integration" }), signal: AbortSignal.timeout(10_000)
  });
  assert.equal(response.status, 201);
  const device = await response.json() as { device: { id: string } };
  return { deviceID: device.device.id, userID, accessToken };
}

for (const scenario of scenarios) {
  const result = await pool.query("INSERT INTO app_users (apple_subject) VALUES ($1) RETURNING id", [`swift-${randomUUID()}`]);
  const userID = result.rows[0].id as string;
  const accessToken = await issueAccessToken(userID);
  if (legacyScenarios.has(scenario)) legacyAuthorizations.add(`Bearer ${accessToken}`);
  else if (!folderScenarios.has(scenario) && !mobileScenarios.has(scenario)
    && scenario !== expiryScenario && scenario !== expiryQueueScenario && scenario !== expiryLimitScenario
    && scenario !== desktopArchiveScenario && scenario !== desktopAutomaticScenario
    && scenario !== desktopConfirmedCloseScenario && scenario !== desktopLocalAutomaticScenario
    && scenario !== desktopPersistentCloseScenario && scenario !== desktopPersistentRemovalScenario
    && scenario !== joinScenario && scenario !== folderStateScenario && scenario !== folderStateRollbackScenario
    && scenario !== boostScenario) {
    semanticAuthorizations.add(`Bearer ${accessToken}`);
  }
  if (scenario === adoptionScenario) capabilityOverrides.set(`Bearer ${accessToken}`, [2, 3]);
  else if (folderScenarios.has(scenario) || (mobileScenarios.has(scenario) && scenario !== mobileAutomaticScenario
    && scenario !== mobileTabsScenario)) {
    // These existing cases deliberately retain their v4 coverage. Only the
    // isolated recovery scenario enables the new recovery bootstrap reader.
    capabilityOverrides.set(`Bearer ${accessToken}`, [2, 3, 4]);
  }
  if (scenario === expiryScenario) capabilityOverrides.set(`Bearer ${accessToken}`, [2, 3, 4]);
  const devices: Device[] = [];
  for (const name of ["Swift A", "Swift B"]) {
    devices.push(await registerDevice(userID, accessToken, name));
  }
  accounts.push({ scenario, userID, devices });
}

async function inspect(userID: string) {
  assert.ok(accounts.some((account) => account.userID === userID));
  const [events, receipts, tabs, folders, boosts] = await Promise.all([
    pool.query("SELECT count(*)::int AS count FROM sync_events WHERE user_id = $1", [userID]),
    pool.query("SELECT count(*)::int AS count FROM sync_mutation_receipts WHERE user_id = $1", [userID]),
    pool.query(`
      SELECT t.id, t.rank, t.space_id AS "spaceID", t.placement, t.url_string AS "urlString",
        t.user_title_override AS title, t.pinned_folder_id AS "pinnedFolderID",
        t.last_activity_at AS "lastActivityAt", t.deleted_at IS NOT NULL AS deleted,
        EXISTS (SELECT 1 FROM sync_tombstones s
          WHERE s.user_id = t.user_id AND s.entity_type = 'tab' AND s.entity_id = t.id) AS tombstoned
      FROM tabs t WHERE t.user_id = $1 ORDER BY t.rank, t.id
    `, [userID]),
    pool.query(`SELECT id, space_id AS "spaceID", parent_folder_id AS "parentFolderID", title,
      system_image_name AS "systemImageName", rank, deleted_at IS NOT NULL AS deleted,
      -- Read through JSON, so the fixture also drives a server from before folder state, which has no column.
      (to_jsonb(folders) ->> 'is_expanded')::boolean AS "isExpanded"
      FROM folders WHERE user_id = $1 ORDER BY rank, id`, [userID]),
    pool.query(`SELECT b.id, b.host, b.css, b.java_script AS "javaScript", b.is_enabled AS "isEnabled", b.title,
      b.deleted_at IS NOT NULL AS deleted,
      EXISTS (SELECT 1 FROM sync_tombstones s
        WHERE s.user_id = b.user_id AND s.entity_type = 'boost' AND s.entity_id = b.id) AS tombstoned
      FROM boosts b WHERE b.user_id = $1 ORDER BY b.id`, [userID])
  ]);
  const deviceIDs = new Set(accounts.find((account) => account.userID === userID)!.devices.map((device) => device.deviceID));
  return {
    eventCount: events.rows[0].count, receiptCount: receipts.rows[0].count, tabs: tabs.rows, folders: folders.rows,
    boosts: boosts.rows,
    attempts: attempts.filter((attempt) => deviceIDs.has(attempt.deviceID)),
    heldDeviceIDs: [...held.keys()],
    observedPulls: observedPulls.filter((pull) => deviceIDs.has(pull.deviceID)),
    expiryAttempts: expiryAttempts.filter((attempt) => deviceIDs.has(attempt.deviceID)),
    heldPullDeviceIDs: [...heldPulls.keys()].filter((deviceID) => deviceIDs.has(deviceID))
  };
}

const control = createServer((incoming, outgoing) => {
  void (async () => {
    if (incoming.method !== "POST" || incoming.url !== "/control") {
      outgoing.writeHead(404);
      outgoing.end();
      return;
    }
    if (incoming.headers.authorization !== `Bearer ${controlToken}`) {
      // Never include the expected or supplied credentials in assertion logs.
      outgoing.writeHead(401, { "content-type": "application/json" });
      outgoing.end(JSON.stringify({ error: "Fixture authorization required" }));
      return;
    }
    const command = JSON.parse((await body(incoming)).toString()) as {
      action: string; deviceID?: string; userID?: string; scenario?: string;
      cursor?: number; versions?: number[]; protocolVersion?: number;
      mutationID?: string; tabID?: string; expectedServerSeq?: number; inactiveForSeconds?: number;
      enabled?: boolean;
    };
    let result: unknown = {};
    if (command.action === "fixture") {
      result = { baseURL, controlURL, controlToken, accounts };
    } else if (command.action === "drop" || command.action === "hold") {
      assert.ok(command.deviceID && accounts.some((account) => account.devices.some((device) => device.deviceID === command.deviceID)));
      modes.set(command.deviceID, command.action);
    } else if (command.action === "release") {
      assert.ok(command.deviceID);
      modes.delete(command.deviceID);
      const response = held.get(command.deviceID);
      held.delete(command.deviceID);
      if (response) sendHeld(response);
    } else if (command.action === "holdpull") {
      assert.ok(command.deviceID && accounts.some((account) => account.devices.some((device) => device.deviceID === command.deviceID)));
      assert.ok(Number.isSafeInteger(command.cursor) && command.cursor! >= 0);
      const protocolVersion = command.protocolVersion ?? 4;
      assert.ok(protocolVersion === 4 || protocolVersion === 5);
      assert.ok(!heldPulls.has(command.deviceID) && !pullModes.has(command.deviceID), "A pull is already armed or held");
      pullModes.set(command.deviceID, { cursor: command.cursor!, protocolVersion });
    } else if (command.action === "releasepull") {
      assert.ok(command.deviceID);
      pullModes.delete(command.deviceID);
      const response = heldPulls.get(command.deviceID);
      heldPulls.delete(command.deviceID);
      if (response) sendHeld(response);
    } else if (command.action === "setcapabilities") {
      const account = accounts.find((account) => account.userID === command.userID);
      assert.ok(account?.scenario === adoptionScenario || account?.scenario === expiryScenario
        || account?.scenario === expiryQueueScenario || account?.scenario === boostScenario,
        "Capability transitions belong to isolated upgrade scenarios");
      // A server that stopped carrying boosts lists the versions before them; no list is the server's own again.
      const allowed = account.scenario === adoptionScenario ? ["[2,3]", "[2,3,4]"]
        : account.scenario === boostScenario ? ["[2,3,4,5]", "[]"] : ["[2,3,4]", "[2,3,4,5]"];
      assert.ok(allowed.includes(JSON.stringify(command.versions)));
      for (const device of account.devices) {
        if (command.versions!.length === 0) capabilityOverrides.delete(`Bearer ${device.accessToken}`);
        else capabilityOverrides.set(`Bearer ${device.accessToken}`, command.versions!);
      }
    } else if (command.action === "setfolderstate") {
      const account = accounts.find((account) => account.userID === command.userID);
      assert.ok(account?.scenario === folderStateRollbackScenario, "Only the rollback scenario loses folder state");
      assert.equal(typeof command.enabled, "boolean");
      for (const device of account.devices) {
        if (command.enabled) withoutFolderState.delete(`Bearer ${device.accessToken}`);
        else withoutFolderState.add(`Bearer ${device.accessToken}`);
      }
    } else if (command.action === "expire") {
      const account = accounts.find((account) => account.userID === command.userID);
      assert.ok(account?.scenario === expiryScenario, "Expiry controls belong to their isolated scenario");
      const device = account.devices.find((candidate) => candidate.deviceID === command.deviceID);
      assert.ok(device && command.mutationID && command.tabID);
      assert.ok(Number.isSafeInteger(command.expectedServerSeq) && command.expectedServerSeq! > 0);
      assert.ok([43200, 86400, 259200, 604800, 2592000].includes(command.inactiveForSeconds!));
      const payload = {
        protocolVersion: 5, mutationID: command.mutationID, deviceID: device.deviceID,
        operations: [{ kind: "expire", entityType: "tab", entityID: command.tabID,
          expectedServerSeq: command.expectedServerSeq, inactiveForSeconds: command.inactiveForSeconds }]
      };
      // Use the real controller/authentication/transaction, independently of
      // Swift ACK fault arms. No fixture SQL mutates tabs or manufactures events.
      const response = await fetch(new URL("/v1/sync/push", upstream), {
        method: "POST", headers: { authorization: `Bearer ${device.accessToken}`, "content-type": "application/json" },
        body: JSON.stringify(payload), signal: AbortSignal.timeout(10_000)
      });
      const decoded = await response.json() as ExpiryAttempt["response"];
      expiryAttempts.push({
        deviceID: device.deviceID, mutationID: command.mutationID, status: response.status, response: decoded,
        digest: createHash("sha256").update(JSON.stringify(canonical({
          protocolVersion: payload.protocolVersion, operations: payload.operations
        }))).digest("hex")
      });
      result = { status: response.status, response: decoded };
    } else if (command.action === "rotate") {
      const account = accounts.find((account) => account.userID === command.userID);
      assert.ok(account?.scenario === "folder-device-rotation" || account?.scenario === expiryQueueScenario,
        "Device rotation belongs to isolated rebootstrap scenarios");
      const device = await registerDevice(account.userID, account.devices[0].accessToken, "Swift rotated device");
      account.devices.push(device);
      result = device;
    } else if (command.action === "inspect") {
      assert.ok(command.userID);
      result = await inspect(command.userID);
    } else if (command.action === "complete") {
      assert.ok(command.scenario && accounts.some((account) => account.scenario === command.scenario));
      const account = accounts.find((account) => account.scenario === command.scenario)!;
      const deviceIDs = new Set(account.devices.map((device) => device.deviceID));
      const scenarioAttempts = attempts.filter((attempt) => deviceIDs.has(attempt.deviceID));
      assert.ok(scenarioAttempts.length > 0, "Completed scenario must send production sync mutations");
      if (account.scenario === mobileAutomaticScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4, 5, 6, 7].includes(attempt.protocolVersion)));
        assert.ok(scenarioAttempts.some((attempt) => attempt.protocolVersion === 5 && attempt.status === 201
          && attempt.outcomeStatuses?.includes("applied") && attempt.hasAutoArchive),
        "The mobile scheduler must commit actual v5 expiry with recovery");
        for (const device of account.devices) {
          assert.ok(scenarioAttempts.some((attempt) => attempt.deviceID === device.deviceID
            && attempt.protocolVersion === 4 && attempt.status === 201),
          "Both mobile scheduler devices must commit ordinary v4 changes");
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both mobile scheduler devices must bootstrap recovery through production v5 pulls");
        }
      } else if (account.scenario === mobileTabsScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4, 5, 6, 7].includes(attempt.protocolVersion)));
        for (const device of account.devices) {
          assert.ok(scenarioAttempts.some((attempt) => attempt.deviceID === device.deviceID
            && attempt.protocolVersion === 7 && attempt.status === 201),
          "Both phones must commit production v7 mobile tab writes");
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && pull.protocolVersion === 7 && pull.cursor === 0 && pull.status === 201),
          "Both phones must bootstrap mobile tabs through a v7 pull from cursor 0");
        }
      } else if (mobileScenarios.has(account.scenario)) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4].includes(attempt.protocolVersion)),
          "Mobile scenarios allow initial v2/v3 bootstrap before v4 adoption");
        for (const device of account.devices) {
          assert.ok(scenarioAttempts.some((attempt) => attempt.deviceID === device.deviceID
            && attempt.protocolVersion === 4 && attempt.status === 201),
          "Both mobile scenario devices must commit production v4 mutations");
        }
      } else if (account.scenario === desktopLocalAutomaticScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4].includes(attempt.protocolVersion)),
          "Local expiry must finish before ordinary sync adoption; no conditional expiry is submitted");
        const seeds = scenarioAttempts.filter((attempt) => attempt.protocolVersion === 2 && attempt.status === 201);
        assert.ok(seeds.some((receipt) => seeds.filter((attempt) => attempt.mutationID === receipt.mutationID
          && attempt.digest === receipt.digest).length >= 2),
        "Adoption must replay the exact surviving-tab seed after its lost ACK");
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both clients must finish current recovery-capable bootstrap after local recovery");
        }
        const state = await inspect(account.userID);
        assert.deepEqual(state.tabs.map((tab) => tab.id).sort(), ["active", "pinned"],
          "The locally archived identity must never be adopted or remotely tombstoned");
        assert.ok(state.tabs.every((tab) => !tab.deleted && !tab.tombstoned));
      } else if (account.scenario === desktopPersistentRemovalScenario) {
        assert.ok(scenarioAttempts.every((attempt) => attempt.protocolVersion === 4));
        const writes = scenarioAttempts.filter((attempt) => attempt.status === 201);
        assert.ok(new Set(writes.map((attempt) => attempt.mutationID)).size >= 6,
          "Persistent removal requires seed, Close, Undo, Redo, second Undo and stale replay");
        assert.ok(writes.some((receipt) => writes.filter((attempt) => attempt.mutationID === receipt.mutationID
          && attempt.digest === receipt.digest).length >= 2),
        "Persistent deletion must replay its exact immutable mutation after a lost ACK");
        assert.ok(writes.some((attempt) => attempt.outcomeStatuses?.length === 2
          && attempt.outcomeStatuses.every((status) => status === "deleted")),
        "Stale creations for both retired identities must receive terminal tombstones");
        for (const device of account.devices) {
          assert.ok(observedPulls.filter((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201).length >= 2,
          "Both clients must repeat recovery-capable bootstrap from fresh SQLite profiles");
        }
        const state = await inspect(account.userID);
        assert.equal(state.tabs.filter((tab) => tab.deleted && tab.tombstoned).length, 2);
        assert.equal(state.tabs.filter((tab) => !tab.deleted && !tab.tombstoned).length, 4);
        assert.ok(state.tabs.some((tab) => tab.id === "pinned" && tab.deleted && tab.tombstoned));
      } else if (account.scenario === desktopPersistentCloseScenario) {
        assert.ok(scenarioAttempts.every((attempt) => attempt.protocolVersion === 4),
          "Persistent unload may only submit ordinary metadata changes");
        const writes = scenarioAttempts.filter((attempt) => attempt.status === 201);
        assert.ok(new Set(writes.map((attempt) => attempt.mutationID)).size >= 3,
          "Persistent close requires the seed, confirmed home reset and later metadata write");
        assert.ok(writes.some((receipt) => writes.filter((attempt) => attempt.mutationID === receipt.mutationID
          && attempt.digest === receipt.digest).length >= 2),
        "Confirmed home reset must replay its exact immutable mutation after a lost ACK");
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both persistent-close clients must finish recovery-capable bootstrap");
        }
        const state = await inspect(account.userID);
        assert.deepEqual(state.tabs.map((tab) => tab.id).sort(), ["anchor", "favorite", "pinned"]);
        assert.ok(state.tabs.every((tab) => !tab.deleted && !tab.tombstoned),
          "Unloading a persistent engine must preserve every server identity");
      } else if (account.scenario === desktopConfirmedCloseScenario) {
        assert.ok(scenarioAttempts.every((attempt) => attempt.protocolVersion === 4),
          "Confirmed manual close and Undo use ordinary v4 semantic mutations");
        const writes = scenarioAttempts.filter((attempt) => attempt.status === 201);
        assert.ok(new Set(writes.map((attempt) => attempt.mutationID)).size >= 3,
          "Confirmed close requires seed, terminal deletion and fresh restoration mutations");
        assert.ok(writes.some((receipt) => writes.filter((attempt) => attempt.mutationID === receipt.mutationID
          && attempt.digest === receipt.digest).length >= 2),
        "Confirmed close must replay its exact immutable mutation after a lost ACK");
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both confirmed-close clients must use the current recovery-capable production transport");
        }
      } else if (account.scenario === desktopArchiveScenario || account.scenario === desktopAutomaticScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [4, 5].includes(attempt.protocolVersion)));
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both desktop Archive clients must bootstrap recovery through production v5 pulls");
        }
        const expiry = scenarioAttempts.filter((attempt) => attempt.protocolVersion === 5 && attempt.status === 201
          && attempt.outcomeStatuses?.includes("applied") && attempt.hasAutoArchive);
        assert.ok(expiry.some((receipt) => expiry.filter((attempt) => attempt.mutationID === receipt.mutationID
          && attempt.digest === receipt.digest).length >= 2),
        "Desktop Archive requires accepted canonical recovery and an exact expiry replay");
        if (account.scenario === desktopArchiveScenario) {
          const writes = scenarioAttempts.filter((attempt) => attempt.protocolVersion === 4 && attempt.status === 201);
          assert.ok(writes.some((receipt) => writes.filter((attempt) => attempt.mutationID === receipt.mutationID
            && attempt.digest === receipt.digest).length >= 2),
          "Desktop Archive restore must replay an immutable production mutation after a lost ACK");
        } else {
          const acceptedIndex = scenarioAttempts.findIndex((attempt) => attempt.protocolVersion === 5
            && attempt.status === 201 && attempt.hasAutoArchive);
          assert.ok(scenarioAttempts.slice(acceptedIndex + 1).some((attempt) => attempt.protocolVersion === 4
            && attempt.status === 201), "Desktop scheduled expiry must be followed by a production restoration write");
        }
      } else if (account.scenario === expiryLimitScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [4, 5].includes(attempt.protocolVersion)));
        assert.ok(scenarioAttempts.some((attempt) => attempt.protocolVersion === 4 && attempt.status === 201 && attempt.compressed),
          "The oversized canonical row must be seeded by a real compressed v4 request");
        assert.ok(scenarioAttempts.some((attempt) => attempt.protocolVersion === 5 && attempt.status === 201
          && attempt.outcomeReasons?.includes("response_limit") && attempt.outcomeStatuses?.includes("applied")
          && attempt.hasAutoArchive), "One real queued batch must retain the oversized tab while expiring its small peer");
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both response-limit clients must read production v5 state");
        }
      } else if (account.scenario === expiryQueueScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4, 5, 6, 7].includes(attempt.protocolVersion)));
        const expiry = scenarioAttempts.filter((attempt) => attempt.protocolVersion === 5 && attempt.status === 201);
        assert.ok(expiry.some((attempt) => attempt.outcomeReasons?.includes("state_changed")),
          "Queued expiry must reject a stale canonical version");
        assert.ok(expiry.some((receipt) => receipt.outcomeStatuses?.includes("applied") && receipt.hasAutoArchive
          && new Set(expiry.filter((attempt) => attempt.mutationID === receipt.mutationID
            && attempt.digest === receipt.digest && attempt.hasAutoArchive).map((attempt) => attempt.deviceID)).size >= 2),
        "Accepted queued expiry must replay unchanged across real device rotation");
        assert.equal(account.devices.length, 3, "Queued expiry must re-register one device");
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Queued expiry clients must complete real v5 bootstrap reads");
        }
        const rotated = account.devices[2];
        assert.ok(observedPulls.some((pull) => pull.deviceID === rotated.deviceID
          && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor > 0 && pull.status === 409),
        "The rotated device must encounter the production v5 bootstrap fence");
      } else if (account.scenario === expiryScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4].includes(attempt.protocolVersion)),
          "Recovery clients retain ordinary v2/v3/v4 mutations");
        for (const device of account.devices) {
          assert.ok(observedPulls.some((pull) => pull.deviceID === device.deviceID
            && [5, 6, 7].includes(pull.protocolVersion) && pull.cursor === 0 && pull.status === 201),
          "Both recovery clients must complete a real v5 bootstrap");
        }
        const expiry = expiryAttempts.filter((attempt) => deviceIDs.has(attempt.deviceID));
        const accepted = expiry.filter((attempt) => attempt.status === 201
          && attempt.response.outcomes?.some((outcome) => outcome.status === "applied")
          && attempt.response.events?.some((event) => event.data?.autoArchive));
        assert.ok(accepted.length > 0, "Recovery requires an accepted production expiry with canonical archive data");
        assert.ok(accepted.some((receipt) => expiry.filter((attempt) => attempt.mutationID === receipt.mutationID
          && attempt.digest === receipt.digest && attempt.status === 201
          && JSON.stringify(canonical(attempt.response)) === JSON.stringify(canonical(receipt.response))).length >= 2),
        "Recovery requires an exact expiry receipt replay");
      } else if (account.scenario === joinScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 4].includes(attempt.protocolVersion) && attempt.status === 201),
          "A join sends its own session as version 2 records and its folders as version 4 operations");
        const pulls = observedPulls.filter((pull) => deviceIDs.has(pull.deviceID));
        assert.ok(pulls.every((pull) => pull.status === 201 && [2, 7].includes(pull.protocolVersion)),
          "An upgrade reads the log at the newest version only, not at each version on the way");
        const joining = account.devices[1];
        assert.deepEqual(
          pulls.filter((pull) => pull.deviceID === joining.deviceID && pull.cursor === 0).map((pull) => pull.protocolVersion),
          [2, 7], "A joining device reads the log from zero once at version 2 and once at the newest version");
        const state = await inspect(account.userID);
        assert.equal(state.tabs.filter((tab) => tab.deleted || tab.tombstoned).length, 1,
          "Only the first device's own deleted tab is gone: the join deletes none of the second device's");
      } else if (account.scenario === folderStateScenario) {
        // One version 4 row is sent a second time with other content, to see the client know that answer.
        assert.deepEqual(scenarioAttempts.filter((attempt) => attempt.status !== 201)
          .map((attempt) => [attempt.protocolVersion, attempt.status]), [[4, 409]]);
        assert.ok(scenarioAttempts.every((attempt) => [2, 4].includes(attempt.protocolVersion)),
          "Folder state travels in version 4 rows, after the first sign-in's version 2 records");
        for (const device of account.devices) {
          assert.ok(scenarioAttempts.some((attempt) => attempt.deviceID === device.deviceID
            && attempt.protocolVersion === 4 && attempt.outcomeStatuses?.includes("applied")),
          "Both devices must open or close a folder through the production server");
        }
        const state = await inspect(account.userID);
        assert.ok(state.folders.length >= 2 && state.folders.every((folder) => typeof folder.isExpanded === "boolean"),
          "Every folder of the account must have a state");
      } else if (account.scenario === folderStateRollbackScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 4].includes(attempt.protocolVersion)));
        // One row was applied with its answer lost, refused as it was by the older schema, and refused
        // without its state because its identity has the receipt of the row as it was. It ran once.
        const failed = scenarioAttempts.filter((attempt) => attempt.status !== 201);
        assert.deepEqual(failed.map((attempt) => attempt.status), [400, 409]);
        const row = scenarioAttempts.filter((attempt) => attempt.mutationID === failed[0].mutationID);
        assert.deepEqual(row.map((attempt) => attempt.status), [201, 400, 409], "One identity through the rewrite");
        assert.equal(row[1].digest, row[0].digest, "Sent again as it was");
        assert.notEqual(row[2].digest, row[0].digest, "Then without its state");
        const state = await inspect(account.userID);
        assert.ok(state.folders.length === 1 && state.folders[0].isExpanded === true,
          "The state set while the server could not take it must arrive once it can");
      } else if (account.scenario === boostScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4, 5, 6, 7].includes(attempt.protocolVersion)));
        const pulls = observedPulls.filter((pull) => deviceIDs.has(pull.deviceID));
        for (const device of account.devices) {
          assert.ok(scenarioAttempts.some((attempt) => attempt.deviceID === device.deviceID
            && attempt.protocolVersion === 6 && attempt.status === 201),
          "Both devices must commit boost writes as version 6 rows");
          assert.ok(pulls.some((pull) => pull.deviceID === device.deviceID
            && pull.protocolVersion >= 6 && pull.cursor === 0 && pull.status === 201),
          "Both devices must start boost sync with a pull from cursor 0");
        }
        const first = pulls.filter((pull) => pull.deviceID === account.devices[0].deviceID);
        const without = first.findIndex((pull) => pull.protocolVersion === 5);
        assert.ok(without > 0 && first.slice(without).some((pull) => pull.protocolVersion >= 6 && pull.cursor === 0),
          "A server without boosts is read at version 5, and boosts return with a pull from cursor 0");
        const state = await inspect(account.userID);
        const gone = state.boosts.filter((boost) => boost.deleted);
        assert.ok(gone.length === 1 && gone[0].tombstoned, "One boost was deleted, for good");
        assert.ok(state.boosts.filter((boost) => !boost.deleted).length >= 3,
          "The boosts of both devices stay, two of them for one site");
      } else if (account.scenario === adoptionScenario) {
        assert.ok(scenarioAttempts.every((attempt) => [2, 3, 4].includes(attempt.protocolVersion)));
        assert.ok(scenarioAttempts.some((attempt) => attempt.protocolVersion === 3 && attempt.status === 201), "Adoption must begin with v3 writes");
        assert.ok(scenarioAttempts.some((attempt) => attempt.protocolVersion === 4 && attempt.status === 201), "Adoption must finish with v4 writes");
      } else {
        const expectedVersion = legacyScenarios.has(account.scenario) ? 2 : folderScenarios.has(account.scenario) ? 4 : 3;
        assert.ok(scenarioAttempts.every((attempt) => attempt.protocolVersion === expectedVersion),
          `Scenario ${account.scenario} must exercise protocol v${expectedVersion}`);
      }
      completed.add(command.scenario);
      await writeFile(reportPath, JSON.stringify({ completed: [...completed].sort(), attempts: attempts.length }), { mode: 0o600 });
    } else {
      throw new Error("Unknown fixture command");
    }
    outgoing.writeHead(200, { "content-type": "application/json" });
    outgoing.end(JSON.stringify(result));
  })().catch((error: unknown) => {
    console.error(error);
    outgoing.writeHead(500, { "content-type": "application/json" });
    outgoing.end(JSON.stringify({ error: "Fixture control failed" }));
  });
});
control.listen(0, "127.0.0.1");
await once(control, "listening");
const controlURL = `http://127.0.0.1:${(control.address() as AddressInfo).port}/control`;
await writeFile(fixturePath, JSON.stringify({ baseURL, controlURL, controlToken, accounts }), { mode: 0o600 });

let closing = false;
async function close(): Promise<void> {
  if (closing) return;
  closing = true;
  for (const value of held.values()) value.response.destroy();
  for (const value of heldPulls.values()) value.response.destroy();
  proxy.closeAllConnections();
  control.closeAllConnections();
  await Promise.all([new Promise<void>((resolve) => proxy.close(() => resolve())), new Promise<void>((resolve) => control.close(() => resolve()))]);
  await server.stop();
  await pool.end();
}
process.once("SIGTERM", () => void close());
process.once("SIGINT", () => void close());
