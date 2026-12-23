import { describe, expect, it } from "vitest";
import { latestMacDownload } from "./download";
import { type Release, releaseAnchors, renderNotes, renderReleases, versionOf } from "./render";

const release = (overrides: Partial<Release>): Release => ({
  id: 1,
  tagName: "v0.5.11-28",
  name: "OpenArc 0.5.11 (28)",
  channel: "stable",
  isLatestStable: false,
  publishedAt: "2026-12-09T19:46:11Z",
  htmlURL: "https://github.com/levochkaa/OpenArc/releases/tag/v0.5.11-28",
  notes: "",
  ...overrides,
});

describe("release notes page", () => {
  it("keeps the stable download link for a publish-time list without assets", () => {
    expect(latestMacDownload([release({})])).toBe("https://github.com/levochkaa/OpenArc/releases/latest");
  });

  it("reads the version and build from the tag, else the name", () => {
    expect(versionOf({ tagName: "v0.5.11-28", name: "" })).toEqual({ version: "0.5.11", build: "28" });
    expect(versionOf({ tagName: "v1.0.0", name: "" })).toEqual({ version: "1.0.0", build: null });
    expect(versionOf({ tagName: "nightly", name: "OpenArc 0.6.0 (30)" })).toEqual({ version: "0.6.0", build: "30" });
  });

  it("renders headings, lists and inline marks, escaping the rest", () => {
    const html = renderNotes("Summary with `code` and **bold** <b>.\n\n## Fixed\n\n- **Sync:** works [now](https://openarcbrowser.app).");
    expect(html).toBe(
      "<p>Summary with <code>code</code> and <strong>bold</strong> &#60;b&#62;.</p><h3>Fixed</h3>" +
        '<ul><li><strong>Sync:</strong> works <a href="https://openarcbrowser.app">now</a>.</li></ul>',
    );
    expect(renderNotes("")).toBe("<p>Fixes and improvements.</p>");
    expect(renderNotes("[x](javascript:alert(1))")).not.toContain("<a");
  });

  it("lists releases newest first, each version's newest build under the version's anchor", () => {
    const releases = [
      release({ id: 25, tagName: "v0.5.10-25", channel: "beta", publishedAt: "2026-12-05T17:10:40Z" }),
      release({ id: 27, tagName: "v0.5.10-27", isLatestStable: true, publishedAt: "2026-12-09T11:22:39Z" }),
      release({ id: 26, tagName: "v0.5.10-26", channel: "beta", publishedAt: "2026-12-06T22:09:45Z" }),
    ];
    const html = renderReleases(releases);
    const ids = [...html.matchAll(/<article class="release" id="([^"]+)"/g)].map((match) => match[1]);
    expect(ids).toEqual(["0.5.10", "0.5.10-26", "0.5.10-25"]);
    expect([27, 26, 25].map((id) => releaseAnchors(releases).get(id))).toEqual(ids);
    expect(html).toContain('<span class="build-anchor" id="0.5.10-27">');
    expect(html).toContain("December 9, 2026");
    expect(html).toContain("Build 27");
    expect(html).toContain('<span class="badge badge-latest">Latest</span>');
    expect(html.match(/badge-beta/g)).toHaveLength(2);
  });
});
