import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { describe, it } from "node:test";
import type pg from "pg";
import type { SyncServer } from "./sync-server.js";
import { stubCredentials, type S3Stub } from "./s3-stub.js";

type Device = { id: string; token: string };
type Summary = {
  id: string; kind: string; url: string; sourceID: string; title: string; excerpt: string | null;
  itemCount: number; createdAt: string; updatedAt: string;
};
type Context = {
  pool: () => pg.Pool;
  baseURL: () => string;
  bucket: () => S3Stub;
  startServer: (extra: NodeJS.ProcessEnv) => Promise<SyncServer>;
  account: () => Promise<{ id: string; devices: [Device, Device] }>;
  post: <T>(path: string, token: string, body: unknown, status?: number, url?: string) => Promise<T>;
};

const png = `data:image/png;base64,${Buffer.from("\x89PNG\r\n\x1a\nicon", "latin1").toString("base64")}`;

function pictures(sourceID: string, ...names: string[]) {
  return {
    kind: "easel", sourceID, title: "Pictures", palette: "vibrant",
    objects: names.map((image) => ({ type: "image", frame: [0, 0, 100, 100], image })),
    images: names.map((name) => ({ name, data: png }))
  };
}

function space(sourceID: string, title = "Reading") {
  return {
    kind: "space", sourceID, title, icon: "📚", colors: ["#3139FB"],
    items: [
      { type: "folder", title: "News" },
      { type: "tab", title: "Paper", url: "https://example.com/paper", favicon: png, parent: 0 },
      { type: "tab", title: "Blog", url: "https://blog.example/" }
    ]
  };
}

/** Waits up to five seconds for the server's background work. */
async function waitFor(condition: () => boolean | Promise<boolean>, what: string): Promise<void> {
  for (let attempt = 0; attempt < 100; attempt++) {
    if (await condition()) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(`Timed out: ${what}`);
}

/** Shared links against the suite's server and disposable PostgreSQL. */
export function registerShareTests({ pool, baseURL, bucket, startServer, account, post }: Context) {
  const request = (path: string, init: RequestInit = {}) =>
    fetch(new URL(path, baseURL()), { redirect: "manual", signal: AbortSignal.timeout(15_000), ...init });
  const publish = (token: string, body: unknown, status = 201) => post<Summary>("/v1/shares", token, body, status);
  const list = async (token: string, query = "") => {
    const response = await request("/v1/shares" + query, { headers: { authorization: `Bearer ${token}` } });
    assert.equal(response.status, 200);
    return (await response.json() as { shares: Summary[] }).shares;
  };
  const remove = (token: string, id: string) =>
    request(`/v1/shares/${id}`, { method: "DELETE", headers: { authorization: `Bearer ${token}` } });

  describe("shared links", () => {
    it("publishes a Space, serves its page and content, and updates the same link", async () => {
      const owner = (await account()).devices[0];
      const first = await publish(owner.token, space("space-1"));
      assert.match(first.id, /^[A-Za-z0-9]{10}$/);
      assert.equal(first.url, `https://openarcbrowser.app/s/${first.id}`);
      assert.deepEqual([first.kind, first.title, first.itemCount, first.sourceID], ["space", "Reading", 2, "space-1"]);

      const content = await request(`/v1/shares/${first.id}`);
      assert.equal(content.status, 200);
      const shared = await content.json() as Record<string, unknown>;
      assert.equal(shared.shareURL, first.url);
      assert.deepEqual(shared.items, space("space-1").items);
      // Nothing about the account or the sidebar it came from.
      assert.deepEqual(Object.keys(shared).sort(),
        ["colors", "createdAt", "icon", "id", "items", "kind", "shareURL", "title", "updatedAt"]);

      const page = await request(`/s/${first.id}`);
      assert.equal(page.status, 200);
      assert.equal(page.headers.get("content-type"), "text/html; charset=utf-8");
      const html = await page.text();
      assert.match(html, /<h1 id="title">Reading<\/h1>/);
      assert.match(html, new RegExp(`href="openarc://share/${first.id}"`));
      assert.match(html, /<meta property="og:title" content="Reading · OpenArc">/);
      const wrongPath = await request(`/q/${first.id}`);
      assert.equal(wrongPath.status, 301);
      assert.equal(wrongPath.headers.get("location"), first.url);

      const again = await publish(owner.token, space("space-1", "Reading list"));
      assert.equal(again.id, first.id);
      assert.equal(again.createdAt, first.createdAt);
      assert.equal(again.title, "Reading list");
      const other = await publish(owner.token, { ...space("folder-1", "News"), kind: "folder" });
      assert.notEqual(other.id, first.id);
      assert.deepEqual((await list(owner.token)).map((share) => share.id), [other.id, first.id]);
    });

    it("lists Easels and Boosts only for owners who request shareVersion 2 or 3", async () => {
      const { token } = (await account()).devices[0];
      const stranger = (await account()).devices[0];
      const first = await publish(token, space("first"));
      const easel = await publish(token, pictures("drawing"));
      const folder = await publish(token, { ...space("folder"), kind: "folder" });
      const boost = await publish(token, {
        kind: "boost", sourceID: "style",
        boost: { host: "example.com", isEnabled: true, css: "", javaScript: "void 0", zappedSelectors: [] }
      });
      const quote = await publish(token, { kind: "quote", text: "Words", url: "https://example.com/" });
      for (const query of ["", "?shareVersion=1", "?shareVersion=4", "?shareVersion=2&shareVersion=2"]) {
        assert.deepEqual(await list(token, query), [quote, folder, first]);
      }
      const query = "?shareVersion=2";
      const all = await list(token, query);
      assert.deepEqual(all, [quote, boost, folder, easel, first]);
      assert.deepEqual(await list(token, "?shareVersion=3"), all);
      assert.deepEqual(await list(token, "?shareVersion=2&includeSplits=true"), all);
      assert.deepEqual(await list(token, "?shareVersion=2&includeSplits=true&includeSplits=true"), all);
      for (const link of all) {
        assert.deepEqual(Object.keys(link).sort(),
          ["createdAt", "excerpt", "id", "itemCount", "kind", "sourceID", "title", "updatedAt", "url"]);
      }
      assert.deepEqual(await list(stranger.token, query), []);
      assert.equal((await request("/v1/shares" + query)).status, 401);
      assert.equal((await remove(stranger.token, easel.id)).status, 404);
      assert.equal((await request(`/s/${easel.id}`)).status, 200);
      assert.equal((await remove(token, boost.id)).status, 204);
      assert.deepEqual(await list(token, query), [quote, folder, easel, first]);
    });

    it("keeps a Split View scoped to its owner, kind and explicit share version", async () => {
      const owner = (await account()).devices[0];
      const stranger = (await account()).devices[0];
      const sourceID = randomUUID();
      const body = {
        kind: "split", sourceID, title: "Reading <pair>", orientation: "horizontal", focusedIndex: 1,
        fractions: [2, 3], panes: [{ title: "First", url: "https://first.example/" }, { url: "https://second.example/" }]
      };
      const folder = await publish(owner.token, { ...space(sourceID), kind: "folder" });
      await publish(owner.token, body, 503);
      const server = await startServer({ OPENARC_SHARE_PUBLISH_VERSION: "3" });
      try {
        const create = (token: string, value: unknown, status = 201) =>
          post<Summary>("/v1/shares", token, value, status, server.url);
        const saved = await create(owner.token, body);
        const other = await create(stranger.token, body);
        assert.notEqual(saved.id, folder.id);
        assert.notEqual(saved.id, other.id);
        assert.equal(saved.url, `https://openarcbrowser.app/s/${saved.id}`);
        assert.deepEqual([saved.kind, saved.sourceID, saved.itemCount], ["split", sourceID, 2]);
        for (const query of ["", "?shareVersion=1", "?shareVersion=2", "?shareVersion=4",
          "?shareVersion=3&shareVersion=3", "?shareVersion=2&shareVersion=3", "?includeSplits=true",
          "?shareVersion=1&includeSplits=true", "?shareVersion=2&includeSplits=false", "?shareVersion=2&includeSplits=1",
          "?shareVersion=2&includeSplits=TRUE", "?shareVersion=2&includeSplits=true&includeSplits=true",
          "?shareVersion=2&includeSplits=true&includeSplits=false", "?shareVersion=2&shareVersion=2&includeSplits=true"]) {
          assert.deepEqual(await list(owner.token, query), [folder]);
        }
        const v3 = "?shareVersion=3";
        const compatible = "?shareVersion=2&includeSplits=true";
        assert.deepEqual(await list(owner.token, compatible), [saved, folder]);
        assert.deepEqual(await list(stranger.token, compatible), [other]);
        assert.deepEqual(await list(owner.token, "?includeSplits=true&shareVersion=2"), [saved, folder]);
        assert.deepEqual(await list(owner.token, v3), [saved, folder]);
        assert.deepEqual(await list(stranger.token, v3), [other]);
        const read = () => request(`/v1/shares/${saved.id}`);
        const content = await (await read()).json() as Record<string, unknown>;
        assert.deepEqual(content, {
          id: saved.id, kind: "split", title: body.title, shareURL: saved.url, orientation: "horizontal",
          focusedIndex: 1, fractions: [0.4, 0.6], panes: body.panes, createdAt: saved.createdAt, updatedAt: saved.updatedAt
        });
        const page = await (await request(`/s/${saved.id}`)).text();
        assert.match(page, /Reading &lt;pair&gt;/);
        assert.doesNotMatch(page, /http-equiv|<iframe|<script|javascript:/i);
        assert.equal(page.match(/openarc:\/\//g)?.length, 1);
        assert.ok(page.includes(`<a class="action" href="openarc://share/${saved.id}">Add to OpenArc</a>`));
        assert.ok(!page.includes(sourceID));
        await create(owner.token, { ...body, fractions: [0, 1] }, 400);
        await create(owner.token, { ...body, items: space("unexpected").items }, 400);
        await publish(owner.token, { ...body, title: "Paused" }, 503);
        assert.deepEqual(await (await read()).json(), content);
        const changed = await create(owner.token, { ...body, orientation: "vertical", title: "Updated" });
        assert.equal(changed.id, saved.id);
        assert.equal(changed.createdAt, saved.createdAt);
        assert.deepEqual(await list(owner.token, v3), [changed, folder]);
        assert.equal((await remove(stranger.token, saved.id)).status, 404);
        assert.equal((await remove(owner.token, saved.id)).status, 204);
        assert.equal((await read()).status, 404);
        assert.deepEqual(await list(stranger.token, v3), [other]);
      } finally {
        await server.stop();
      }
    });

    it("gives the same quote one link and a different quote another", async () => {
      const owner = (await account()).devices[0];
      const quote = { kind: "quote", text: "Words worth\nkeeping", title: "Essay", url: "https://example.com/essay#:~:text=Words", favicon: png };
      const first = await publish(owner.token, quote);
      assert.equal(first.url, `https://openarcbrowser.app/q/${first.id}`);
      assert.equal(first.excerpt, "Words worth keeping");
      assert.equal((await publish(owner.token, quote)).id, first.id);
      assert.notEqual((await publish(owner.token, { ...quote, text: "Other words" })).id, first.id);
      const html = await (await request(`/q/${first.id}`)).text();
      assert.match(html, /<p>Words worth<\/p>\n<p>keeping<\/p>/);
      assert.match(html, /Read it on example.com/);
    });

    it("shares an Easel with its pictures, replaces them on update and drops them with the link", async () => {
      const owner = (await account()).devices[0];
      const easel = (picture: string) => ({
        kind: "easel", sourceID: "easel-1", title: "Trip", palette: "chill",
        objects: [
          { type: "text", frame: [200, 35, 600, 72], string: "Trip", style: "h2", font: "hip" },
          { type: "image", frame: [0, 200, 300, 200], image: "p.png", alt: "A red barn" },
          { type: "link", frame: [400, 200, 300, 300], url: "https://example.com/post", title: "Post", image: "card.png" }
        ],
        images: [{ name: "p.png", data: picture }]
      });
      const first = await publish(owner.token, easel(png));
      assert.deepEqual([first.kind, first.itemCount, first.url], ["easel", 3, `https://openarcbrowser.app/s/${first.id}`]);
      const page = await request(`/s/${first.id}`);
      assert.equal(page.status, 200);
      assert.match(page.headers.get("content-security-policy") ?? "", /img-src 'self' data:/);
      const html = await page.text();
      assert.match(html, new RegExp(`<img src="/s/${first.id}/images/p.png" alt="A red barn"`));
      // The card's picture was not sent, so its card has none.
      assert.ok(!html.includes("card.png"));
      const image = await request(`/s/${first.id}/images/p.png`);
      assert.equal(image.status, 200);
      assert.equal(image.headers.get("content-type"), "image/png");
      assert.equal(Buffer.from(await image.arrayBuffer()).toString("latin1"), "\x89PNG\r\n\x1a\nicon");
      assert.equal((await request(`/s/${first.id}/images/card.png`)).status, 404);
      const shared = await (await request(`/v1/shares/${first.id}`)).json() as Record<string, unknown>;
      assert.equal(shared.palette, "chill");
      assert.equal((shared.objects as unknown[]).length, 3);

      const keys = async () => (await pool().query("SELECT object_key FROM share_images WHERE share_id = $1", [first.id]))
        .rows.map((row) => row.object_key as string);
      const [firstKey] = await keys();
      assert.match(firstKey, new RegExp(`^shares/${first.id}/[a-f0-9]{32}$`));
      assert.equal(bucket().objects.get(firstKey)?.contentType, "image/png");
      // Postgres keeps only what describes the picture.
      const columns = await pool().query(
        "SELECT column_name FROM information_schema.columns WHERE table_name = 'share_images' ORDER BY column_name");
      assert.deepEqual(columns.rows.map((row) => row.column_name), ["content_type", "name", "object_key", "share_id", "size"]);

      const gif = `data:image/gif;base64,${Buffer.from("GIF89a-new").toString("base64")}`;
      const again = await publish(owner.token, easel(gif));
      assert.equal(again.id, first.id);
      const replaced = await request(`/s/${first.id}/images/p.png`);
      assert.equal(replaced.headers.get("content-type"), "image/gif");
      assert.equal(Buffer.from(await replaced.arrayBuffer()).toString(), "GIF89a-new");
      const [secondKey] = await keys();
      assert.notEqual(secondKey, firstKey);
      await waitFor(() => !bucket().objects.has(firstKey), "the replaced picture leaves the bucket");
      assert.equal((await remove(owner.token, first.id)).status, 204);
      assert.deepEqual(await keys(), []);
      await waitFor(() => !bucket().objects.has(secondKey), "a removed link's picture leaves the bucket");
      await waitFor(async () => {
        const queued = await pool().query("SELECT 1 FROM share_object_deletions WHERE object_key = ANY($1)", [[firstKey, secondKey]]);
        return queued.rowCount === 0;
      }, "completed deletions leave the queue");
      assert.equal((await request(`/s/${first.id}/images/p.png`)).status, 404);

      // An account deleted with a shared Easel takes its pictures out of the bucket too.
      const leaving = (await account()).devices[0];
      const kept = await publish(leaving.token, { ...easel(png), sourceID: "easel-leaving" });
      const [keptKey] = (await pool().query("SELECT object_key FROM share_images WHERE share_id = $1", [kept.id])).rows
        .map((row) => row.object_key as string);
      assert.ok(bucket().objects.has(keptKey));
      const deleted = await request("/v1/account", { method: "DELETE", headers: { authorization: `Bearer ${leaving.token}` } });
      assert.equal(deleted.status, 204);
      await waitFor(() => !bucket().objects.has(keptKey), "a deleted account's pictures leave the bucket");
    });

    it("keeps the bucket private and serves only the current link's referenced images without caching", async () => {
      const { token } = (await account()).devices[0];
      const body = pictures("private", "visible.png");
      body.images.push({ name: "unused.png", data: png });
      const { id } = await publish(token, body);
      const image = `/s/${id}/images/visible.png`;
      const key = (await pool().query("SELECT object_key FROM share_images WHERE share_id=$1 AND name='visible.png'", [id])).rows[0].object_key;
      const direct = await fetch(`${bucket().url}/${stubCredentials.bucket}/${key}`);
      assert.equal(direct.status, 403);
      assert.equal((await request(`/s/${id}/images/unused.png`)).status, 404);
      for (const path of [image, `/s/${id}`, `/v1/shares/${id}`]) {
        const response = await request(path);
        assert.equal(response.status, 200);
        assert.equal(response.headers.get("cache-control"), "no-store");
        assert.ok(!(await response.text()).includes(key));
      }
      await publish(token, pictures("private"));
      assert.equal((await request(image)).status, 404);
      await waitFor(() => !bucket().objects.has(key), "picture removed on republish without images");
    });

    it("can pause Easel and Boost publishing without losing existing pages or the ability to unshare", async () => {
      const { token } = (await account()).devices[0];
      const easel = await publish(token, pictures("drawing", "old.png"));
      const body = {
        kind: "boost", sourceID: "style",
        boost: { host: "example.com", isEnabled: true, css: "", javaScript: "void 0", zappedSelectors: [] }
      };
      const boost = await publish(token, body);
      const server = await startServer({ OPENARC_SHARE_PUBLISH_VERSION: "1" });
      const headers = { authorization: `Bearer ${token}` };
      const paused = (path: string, init: RequestInit = {}) =>
        fetch(new URL(path, server.url), { redirect: "manual", signal: AbortSignal.timeout(15_000), ...init });
      try {
        await post("/v1/shares", token, pictures("drawing", "new.png"), 503, server.url);
        await post("/v1/shares", token, { ...body, sourceID: "new" }, 503, server.url);
        await post("/v1/shares", token, { ...body, boost: { ...body.boost, css: "a{}" } }, 503, server.url);
        const legacy = await post<Summary>("/v1/shares", token, space("space"), 201, server.url);
        const listed = await paused("/v1/shares?shareVersion=2", { headers });
        assert.deepEqual(await listed.json(), { shares: [legacy, boost, easel] });
        for (const path of [`/s/${easel.id}`, `/s/${easel.id}/images/old.png`, `/s/${boost.id}`]) {
          assert.equal((await paused(path)).status, 200);
        }
        assert.equal((await paused(`/s/${easel.id}/images/new.png`)).status, 404);
        assert.equal((await paused(`/v1/shares/${boost.id}`, { method: "DELETE", headers })).status, 204);
        assert.equal((await paused(`/s/${boost.id}`)).status, 404);
      } finally {
        await server.stop();
        await remove(token, easel.id);
      }
    });

    it("refuses pictures without storage and leaves the previous link intact", async () => {
      const { token } = (await account()).devices[0];
      const { id } = await publish(token, pictures("disabled", "old.png"));
      const settings = Object.fromEntries(Object.keys(bucket().environment).map((name) => [name, ""]));
      const server = await startServer(settings);
      try {
        await post("/v1/shares", token, pictures("disabled", "new.png"), 503, server.url);
        await post("/v1/shares", token, pictures("no-pictures"), 201, server.url);
        assert.equal((await request(`/s/${id}/images/old.png`)).status, 200);
      } finally {
        await server.stop();
        await remove(token, id);
      }
    });

    it("throttles reads per forwarded address before fetching another picture", async () => {
      const { token } = (await account()).devices[0];
      const { id } = await publish(token, pictures("throttle", "p.png"));
      const get = (ip: string) => request(`/s/${id}/images/p.png`, { headers: { "x-forwarded-for": ip } });
      const responses = await Promise.all(Array.from({ length: 70 }, () => get("203.0.113.25")));
      const refused = responses.filter((response) => response.status === 429);
      assert.ok(refused.length > 0);
      assert.ok(refused.every((response) => Number(response.headers.get("retry-after")) > 0));
      assert.ok(responses.filter((response) => response.status === 200).length >= 60);
      assert.equal((await get("203.0.113.26")).status, 200);
      await remove(token, id);
    });

    it("checks the combined picture limit before the first upload", async () => {
      const { token } = (await account()).devices[0];
      const body = pictures("too-many-bytes", "a.gif", "b.gif", "c.gif", "d.gif");
      const bytes = Buffer.alloc(1400 * 1024);
      bytes.write("GIF89a");
      for (const image of body.images) image.data = `data:image/gif;base64,${bytes.toString("base64")}`;
      const error = await post<{ message: string }>("/v1/shares", token, body, 400);
      assert.match(error.message, /too large together/);
      assert.deepEqual(await list(token), []);
    });

    it("refuses redirects and wrong-length objects from storage", async () => {
      const { token } = (await account()).devices[0];
      const { id } = await publish(token, pictures("length", "p.png"));
      const image = `/s/${id}/images/p.png`;
      const key = (await pool().query("SELECT object_key FROM share_images WHERE share_id=$1", [id])).rows[0].object_key;
      const stored = bucket().objects.get(key)!;
      stored.body = Buffer.alloc(stored.body.length + 1);
      assert.equal((await request(image)).status, 502);
      // A followed redirect would return the same byte count as the original.
      bucket().faults.redirectGet = new URL("/redirect-target", bucket().url).href;
      try {
        assert.equal((await request(image)).status, 502);
      } finally {
        delete bucket().faults.redirectGet;
      }
      await remove(token, id);
    });

    it("keeps the old version and queues uncertain uploads after storage or database failure", async () => {
      const { token } = (await account()).devices[0];
      const { id } = await publish(token, pictures("rollback", "original.png"));
      const prefix = `shares/${id}/`;
      const keys = () => [...bucket().objects.keys()].filter((key) => key.startsWith(prefix));
      const [original] = keys();
      const replacement = pictures("rollback", "a.png", "b.png");
      bucket().faults.failAfterPut = 2;
      await publish(token, replacement, 502);
      await pool().query("ALTER TABLE share_images ADD CONSTRAINT fail_insert CHECK (name <> 'b.png') NOT VALID");
      try {
        await publish(token, replacement, 500);
      } finally {
        await pool().query("ALTER TABLE share_images DROP CONSTRAINT fail_insert");
      }
      assert.equal((await request(`/s/${id}/images/original.png`)).status, 200);
      assert.equal((await request(`/s/${id}/images/a.png`)).status, 404);
      const queued = await pool().query("SELECT object_key FROM share_object_deletions WHERE object_key LIKE $1", [prefix + "%"]);
      const pending = new Set(queued.rows.map((row) => row.object_key));
      assert.ok(!pending.has(original));
      for (const key of keys()) if (key !== original) assert.ok(pending.has(key), "untracked upload");
      await pool().query("UPDATE share_object_deletions SET queued_at=now() WHERE object_key LIKE $1", [prefix + "%"]);
      await remove(token, id);
      await waitFor(() => keys().length === 0, "cleanup after rollback");
    });

    it("retries a failed deletion without blocking other pictures or exposing removed links", async () => {
      const { token } = (await account()).devices[0];
      const { id } = await publish(token, pictures("retry", "a.png", "b.png"));
      const [blocked, other] = [...bucket().objects.keys()].filter((key) => key.startsWith(`shares/${id}/`)).sort();
      bucket().faults.failDelete = blocked;
      try {
        assert.equal((await remove(token, id)).status, 204);
        assert.equal((await request(`/s/${id}/images/a.png`)).status, 404);
        await waitFor(() => !bucket().objects.has(other), "unrelated picture deleted");
        assert.ok(bucket().objects.has(blocked));
      } finally {
        delete bucket().faults.failDelete;
      }
      await pool().query("UPDATE share_object_deletions SET queued_at=now() WHERE object_key=$1", [blocked]);
      const restarted = await startServer({});
      try {
        await waitFor(() => !bucket().objects.has(blocked), "retry on startup");
      } finally {
        await restarted.stop();
      }
    });

    it("shares a Boost that reads back as the sync protocol's and warns of its script on the page", async () => {
      const owner = (await account()).devices[0];
      const boost = {
        host: "example.com", isEnabled: false, css: "a { color: red }", javaScript: "console.log(1)",
        zappedSelectors: ["#ad"], style: { fontFamily: "Georgia", textZoom: 1.1 }
      };
      const share = await publish(owner.token, { kind: "boost", sourceID: "boost-1", boost });
      assert.deepEqual([share.kind, share.title, share.excerpt], ["boost", "example.com", "example.com"]);
      const shared = await (await request(`/v1/shares/${share.id}`)).json() as { boost: Record<string, unknown> };
      assert.deepEqual(shared.boost, { ...boost, isEnabled: true });
      const html = await (await request(`/s/${share.id}`)).text();
      assert.match(html, /Boost for example.com/);
      assert.match(html, /runs its own JavaScript on example.com/);
      assert.match(html, new RegExp(`href="openarc://share/${share.id}"`));
    });

    it("lets only the owner remove a link, after which its page says so", async () => {
      const owner = (await account()).devices[0];
      const stranger = (await account()).devices[0];
      const share = await publish(owner.token, space("space-2"));
      assert.equal((await remove(stranger.token, share.id)).status, 404);
      assert.equal((await request(`/s/${share.id}`)).status, 200);
      assert.equal((await remove(owner.token, share.id)).status, 204);
      assert.equal((await remove(owner.token, share.id)).status, 404);
      const page = await request(`/s/${share.id}`);
      assert.equal(page.status, 404);
      assert.match(await page.text(), /This link was removed/);
      assert.equal((await request(`/v1/shares/${share.id}`)).status, 404);
      assert.deepEqual(await list(owner.token), []);
    });

    it("limits publishes per hour and removes links with the account", async () => {
      const owner = await account();
      const token = owner.devices[0].token;
      await pool().query(`INSERT INTO share_publishes (user_id, published_at)
        SELECT $1, now() - interval '2 days' FROM generate_series(1, 80)`, [owner.id]);
      await pool().query(`INSERT INTO share_publishes (user_id)
        SELECT $1 FROM generate_series(1, 59)`, [owner.id]);
      const last = await publish(token, space("space-3"));
      const refused = await post<{ message: string }>("/v1/shares", token, space("space-4"), 429);
      assert.match(refused.message, /Too many shared links/);
      const counted = await pool().query("SELECT count(*)::int AS count FROM share_publishes WHERE user_id = $1", [owner.id]);
      assert.equal(counted.rows[0].count, 60, "Publishes older than a day are dropped");

      await pool().query("DELETE FROM app_users WHERE id = $1", [owner.id]);
      assert.equal((await request(`/s/${last.id}`)).status, 404);
    });

    it("limits publishes per day and the pictures an account's Easels keep", async () => {
      const owner = await account();
      const token = owner.devices[0].token;
      await pool().query(`INSERT INTO share_publishes (user_id, published_at)
        SELECT $1, now() - interval '3 hours' FROM generate_series(1, 199)`, [owner.id]);
      await publish(token, space("space-day-1"));
      const refused = await post<{ message: string }>("/v1/shares", token, space("space-day-2"), 429);
      assert.match(refused.message, /Too many shared links today/);

      const other = await account();
      const otherToken = other.devices[0].token;
      const easel = (sourceID: string) => ({
        kind: "easel", sourceID, title: "Pictures", palette: "vibrant",
        objects: [{ type: "image", frame: [0, 0, 100, 100], image: "p.png" }],
        images: [{ name: "p.png", data: png }]
      });
      const first = await publish(otherToken, easel("easel-q1"));
      // Another of the account's Easels already keeps almost the whole room.
      await pool().query(`INSERT INTO share_images (share_id, name, content_type, size, object_key)
        VALUES ($1, 'big.png', 'image/png', 52428790, $2)`, [first.id, `shares/${first.id}/stand-in`]);
      const tooLarge = await post<{ message: string }>("/v1/shares", otherToken, easel("easel-q2"), 413);
      assert.match(tooLarge.message, /would pass 50 MB/);
      // Publishing the same Easel again replaces its own pictures, which do not count twice.
      await publish(otherToken, easel("easel-q1"));
    });

    it("refuses unsafe content before storing it", async () => {
      const owner = (await account()).devices[0];
      const unsafe = { ...space(randomUUID()), items: [{ type: "tab", url: "javascript:alert(1)" }] };
      const error = await post<{ message: string }>("/v1/shares", owner.token, unsafe, 400);
      assert.match(error.message, /items\.0\.url/);
      assert.deepEqual(await list(owner.token), []);
    });
  });
}
