import { describe, expect, it } from "vitest";
import { createSite } from "../i18n/site";
import { latestMacDownload } from "./download";
import { betaAddress, type Release, releaseAnchors, renderNotes, renderReleases, versionOf } from "./render";
import { fingerprint, translatedNotesIn } from "./translation";

const release = (overrides: Partial<Release>): Release => ({
  id: 1,
  tagName: "v0.5.11-28",
  name: "OpenArc 0.5.11 (28)",
  channel: "stable",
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

  const releases = [
    release({ id: 25, tagName: "v0.5.10-25", publishedAt: "2026-12-05T17:10:40Z" }),
    release({ id: 27, tagName: "v0.5.10-27", publishedAt: "2026-12-09T11:22:39Z", notes: "Faster." }),
    release({ id: 28, tagName: "v0.6.0-28", channel: "beta", publishedAt: "2026-12-10T22:09:45Z", htmlURL: "https://github.com/beta" }),
  ];

  it("lists stable releases newest first, each version's newest build under the version's anchor", () => {
    const html = renderReleases(releases);
    const ids = [...html.matchAll(/<article class="release" id="([^"]+)"/g)].map((match) => match[1]);
    expect(ids).toEqual(["0.5.10", "0.5.10-25"]);
    expect([27, 25].map((id) => releaseAnchors(releases).get(id))).toEqual(ids);
    expect(html).toContain('<span class="build-anchor" id="0.5.10-27">');
    expect(html).toContain("December 9, 2026");
    expect(html).toContain("Build 27");
    expect(html.match(/class="badge"/g)).toHaveLength(1);
  });

  it("marks a release for Android alone and leaves the latest one for computers its badge", () => {
    const file = (name: string) => ({ id: 1, name, contentType: "", size: null, downloadCount: null, downloadURL: name });
    const html = renderReleases([
      release({ id: 30, tagName: "v0.6.3-49", publishedAt: "2026-12-25T17:38:51Z", assets: [file("OpenArc-Android-0.6.3-49-arm64.apk")] }),
      release({ id: 29, tagName: "v0.6.2-48", publishedAt: "2026-12-25T14:47:01Z", assets: [file("OpenArc.dmg")] }),
      ...releases,
    ]);
    expect([...html.matchAll(/class="badge">([^<]+)/g)].map((match) => match[1])).toEqual(["Android", "Latest"]);
  });

  it("sends a beta's anchor to GitHub, and no stable one", () => {
    expect(betaAddress(releases, "0.6.0")).toBe("https://github.com/beta");
    expect(betaAddress(releases, "0.6.0-28")).toBe("https://github.com/beta");
    expect(betaAddress(releases, "0.5.10")).toBeUndefined();
  });

  it("shows a translation only while it is of the release's English notes", () => {
    const site = createSite("de", "/releases/", {});
    const notes = (source: string) =>
      renderReleases(releases, site, { "v0.5.10-27": { source: fingerprint(source), html: "<p>Schneller.</p>" } });
    const list = document.createElement("div");
    list.innerHTML = notes("Faster.\r\n");
    expect(list.querySelector(".release-notes")?.outerHTML).toContain("<p>Schneller.</p>");
    expect(list.querySelector(".release-notes")?.hasAttribute("lang")).toBe(false);
    // The browser reads the translation back from the page before it renders the list again.
    expect(renderReleases(releases, site, translatedNotesIn(list))).toBe(notes("Faster."));

    list.innerHTML = notes("Slower.");
    expect(list.querySelector(".release-notes")?.innerHTML).toBe("<p>Faster.</p>");
    expect(list.querySelector(".release-notes")?.getAttribute("lang")).toBe("en");
  });
});
