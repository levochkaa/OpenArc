import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { describe, it } from "node:test";
import type pg from "pg";
import type { S3Stub } from "./s3-stub.js";

type Device = { id: string; token: string };
type Summary = {
  id: string; kind: string; url: string; sourceID: string; title: string; excerpt: string | null;
  itemCount: number; createdAt: string; updatedAt: string;
};
type Context = {
  pool: () => pg.Pool;
  baseURL: () => string;
  bucket: () => S3Stub;
  account: () => Promise<{ id: string; devices: [Device, Device] }>;
  post: <T>(path: string, token: string, body: unknown, status?: number) => Promise<T>;
};

const png = `data:image/png;base64,${Buffer.from("\x89PNG\r\n\x1a\nicon", "latin1").toString("base64")}`;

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
async function waitFor(condition: () => boolean, what: string): Promise<void> {
  for (let attempt = 0; attempt < 100; attempt++) {
    if (condition()) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(`Timed out: ${what}`);
}

/** Shared links against the suite's server and disposable PostgreSQL. */
export function registerShareTests({ pool, baseURL, bucket, account, post }: Context) {
  const request = (path: string, init: RequestInit = {}) =>
    fetch(new URL(path, baseURL()), { redirect: "manual", signal: AbortSignal.timeout(15_000), ...init });
  const publish = (token: string, body: unknown, status = 201) => post<Summary>("/v1/shares", token, body, status);
  const list = async (token: string) => {
    const response = await request("/v1/shares", { headers: { authorization: `Bearer ${token}` } });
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
      assert.equal(first.url, `https://openarc.su/s/${first.id}`);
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

    it("gives the same quote one link and a different quote another", async () => {
      const owner = (await account()).devices[0];
      const quote = { kind: "quote", text: "Words worth\nkeeping", title: "Essay", url: "https://example.com/essay#:~:text=Words", favicon: png };
      const first = await publish(owner.token, quote);
      assert.equal(first.url, `https://openarc.su/q/${first.id}`);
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
      assert.deepEqual([first.kind, first.itemCount, first.url], ["easel", 3, `https://openarc.su/s/${first.id}`]);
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
      assert.match(firstKey, new RegExp(`^shares/${first.id}/[A-Za-z0-9]{10}$`));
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
      const queued = await pool().query("SELECT count(*)::int AS count FROM share_object_deletions");
      assert.equal(queued.rows[0].count, 0);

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
