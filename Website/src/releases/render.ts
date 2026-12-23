/** The release notes page (`/releases`): every published version, newest first. The same function renders the list
 * into the page at build time and again in the browser from the live API, so a release published after the deploy
 * shows without one. */

export type ReleaseChannel = "stable" | "beta";

export type ReleaseAsset = {
  id: number;
  name: string;
  contentType: string;
  size: number | null;
  downloadCount: number | null;
  downloadURL: string;
  platform?: "macos" | "windows" | "linux" | "android";
  /** The edition an archive or disk image holds: chrome, the default, or another set of engines; cef in older releases. */
  edition?: "chrome" | "full" | "ladybird" | "webkit" | "cef" | null;
};

export type Release = {
  id: number;
  tagName: string;
  name: string;
  channel: ReleaseChannel;
  isLatestStable: boolean;
  publishedAt: string | null;
  htmlURL: string;
  notes: string;
  /** The saved list used to publish the release notes can omit assets. */
  assets?: ReleaseAsset[];
};

export type ReleasesResponse = { releases: Release[] };

export const releasesApiUrl = "https://api.openarcbrowser.app/v1/releases?limit=100";

/** A release's version and build from its tag (`v0.5.11-28`), else from its name (`OpenArc 0.5.11 (28)`). */
export function versionOf(release: Pick<Release, "tagName" | "name">): { version: string; build: string | null } {
  const tag = /^v?(\d+(?:\.\d+)*)(?:-(\d+))?$/.exec(release.tagName.trim());
  if (tag) {
    return { version: tag[1], build: tag[2] ?? null };
  }
  const name = /(\d+(?:\.\d+)+)(?:\s*\((\d+)\))?/.exec(release.name);
  if (name) {
    return { version: name[1], build: name[2] ?? null };
  }
  return { version: release.tagName.replace(/^v/, ""), build: null };
}

const dateFormatter = new Intl.DateTimeFormat("en-US", {
  month: "long",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});

export function formatDate(value: string | null): string | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : dateFormatter.format(date);
}

function escapeHTML(text: string): string {
  return text.replace(/[&<>"']/g, (character) => `&#${character.charCodeAt(0)};`);
}

/** Inline Markdown: `code`, **bold**, *italic* and [links](https://…); everything else is text. */
export function renderInline(text: string): string {
  const pattern = /`([^`]+)`|\*\*([^*]+)\*\*|\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)|\*([^*\s][^*]*)\*/g;
  let out = "";
  let last = 0;
  for (const match of text.matchAll(pattern)) {
    out += escapeHTML(text.slice(last, match.index));
    const [, code, bold, label, href, italic] = match;
    if (code !== undefined) out += `<code>${escapeHTML(code)}</code>`;
    else if (bold !== undefined) out += `<strong>${renderInline(bold)}</strong>`;
    else if (label !== undefined) out += `<a href="${escapeHTML(href)}">${renderInline(label)}</a>`;
    else out += `<em>${renderInline(italic)}</em>`;
    last = (match.index ?? 0) + match[0].length;
  }
  return out + escapeHTML(text.slice(last));
}

/** Release notes are Markdown with headings, `-` lists, paragraphs and inline marks; nothing else is rendered. */
export function renderNotes(notes: string): string {
  type Block = { kind: "heading" | "list" | "paragraph"; lines: string[] };
  const blocks: Block[] = [];
  for (const rawLine of notes.replace(/\r\n?/g, "\n").split("\n")) {
    const line = rawLine.trim();
    const last = blocks.at(-1);
    if (!line) {
      blocks.push({ kind: "paragraph", lines: [] });
    } else if (/^#{1,6}\s/.test(line)) {
      blocks.push({ kind: "heading", lines: [line.replace(/^#+\s+/, "")] });
    } else if (/^[-*]\s/.test(line)) {
      const item = line.replace(/^[-*]\s+/, "");
      if (last?.kind === "list") last.lines.push(item);
      else blocks.push({ kind: "list", lines: [item] });
    } else if (last?.kind === "list" && /^\s{2,}/.test(rawLine)) {
      last.lines[last.lines.length - 1] += ` ${line}`;
    } else if (last?.kind === "paragraph") {
      last.lines.push(line);
    } else {
      blocks.push({ kind: "paragraph", lines: [line] });
    }
  }
  const html = blocks
    .filter((block) => block.lines.length > 0)
    .map((block) => {
      if (block.kind === "heading") return `<h3>${renderInline(block.lines[0])}</h3>`;
      if (block.kind === "list") return `<ul>${block.lines.map((item) => `<li>${renderInline(item)}</li>`).join("")}</ul>`;
      return `<p>${renderInline(block.lines.join(" "))}</p>`;
    })
    .join("");
  return html || "<p>Fixes and improvements.</p>";
}

function newestFirst(releases: Release[]): Release[] {
  return [...releases].sort((a, b) => Date.parse(b.publishedAt ?? "") - Date.parse(a.publishedAt ?? ""));
}

/** The anchor of each release's entry on `/releases/`, by release id: the version (`0.5.11`) for its newest build,
 * else the version with the build (`0.5.11-28`). */
export function releaseAnchors(releases: Release[]): Map<number, string> {
  const seen = new Set<string>();
  return new Map(
    newestFirst(releases).map((release) => {
      const { version, build } = versionOf(release);
      const isNewestOfVersion = !seen.has(version);
      seen.add(version);
      return [release.id, isNewestOfVersion ? version : `${version}-${build ?? release.id}`];
    }),
  );
}

/** Published releases newest first, each under its version's anchor (`#0.5.11`, the newest build of that version)
 * and its build's (`#0.5.11-28`). */
export function renderReleases(releases: Release[]): string {
  const anchors = releaseAnchors(releases);
  return newestFirst(releases)
    .map((release) => {
      const { version, build } = versionOf(release);
      const buildId = build ? `${version}-${build}` : null;
      const id = anchors.get(release.id) ?? version;
      const date = formatDate(release.publishedAt);
      const isBeta = release.channel === "beta";
      const badges = [
        `<span class="badge ${isBeta ? "badge-beta" : "badge-stable"}">${isBeta ? "Beta" : "Stable"}</span>`,
        release.isLatestStable ? `<span class="badge badge-latest">Latest</span>` : "",
      ].join("");
      return `<article class="release" id="${escapeHTML(id)}" aria-labelledby="${escapeHTML(id)}-title">${
        buildId && buildId !== id ? `<span class="build-anchor" id="${escapeHTML(buildId)}"></span>` : ""
      }<header class="release-meta">${date ? `<time datetime="${escapeHTML(release.publishedAt ?? "")}">${date}</time>` : ""}<h2 id="${escapeHTML(
        id,
      )}-title"><a class="version-link" href="#${escapeHTML(id)}">${escapeHTML(version)}</a></h2><p class="release-build">${
        build ? `Build ${escapeHTML(build)}` : ""
      }</p><div class="badges">${badges}</div></header><div class="release-notes">${renderNotes(release.notes)}</div></article>`;
    })
    .join("");
}
