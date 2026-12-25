/** The release notes page (`/releases`): every stable version, newest first; betas are on GitHub alone. The
 * same function renders the list into the page at build time and again in the browser from the live API, so a release published after the deploy
 * shows without one, in English until the site has its translation. */

import type { Language } from "../i18n/languages";
import { createSite, formatDate, type Site } from "../i18n/site";
import { fingerprint, type TranslatedNotes } from "./translation";

const english = createSite("en", "/releases/", {});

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
  publishedAt: string | null;
  htmlURL: string;
  notes: string;
  /** The saved list used to publish the release notes can omit assets. */
  assets?: ReleaseAsset[];
};

/** A version of the iPhone and iPad app, from the App Store. */
export type StoreRelease = {
  version: string;
  publishedAt: string;
  notes: string;
  /** The API leaves the build out, and the translations too: only the website's build knows them. */
  build?: string;
  translations?: Partial<Record<Language, string>>;
};

/** `ios` is in the list saved for the website's build alone; the API has the store's current version at its own address. */
export type ReleasesResponse = { releases: Release[]; ios?: StoreRelease[] };

/** What the page sorts releases by; each has a section of its own under this id. */
export const platforms = ["desktop", "ios", "android"] as const;
export type Platform = (typeof platforms)[number];

/** The computers' systems, a choice inside the desktop section: ids in the address and names in the notes. */
export const systems = { mac: "Mac", windows: "Windows", linux: "Linux" } as const;
export type System = keyof typeof systems;
const systemIds = Object.keys(systems) as System[];
export const isSystem = (id: string): id is System => id in systems;

/** The systems a heading of the notes is about ("Windows and Linux"), none for a heading about anything else. The names
 * are the same in every language, with a short word between them at most. */
function headingSystems(heading: string): System[] {
  const named = systemIds.filter((id) => heading.includes(systems[id]));
  const rest = named.reduce((text, id) => text.replace(systems[id], ""), heading).trim();
  return rest.length <= 8 ? named : [];
}

const systemFiles: Record<System, RegExp> = { mac: /\.(dmg|zip)$/i, windows: /\.exe$/i, linux: /\.(AppImage|deb|rpm)$/i };

/** The systems a release has installers for, none while its files are unknown. */
const releaseSystems = ({ assets = [] }: Release) => systemIds.filter((id) => assets.some(({ name }) => systemFiles[id].test(name)));

/** Marks what belongs to some systems alone. */
const forSystems = (ids: System[]) => (ids.length ? ` data-for="${ids.join(" ")}"` : "");

export const releasesApiUrl = "https://api.openarcbrowser.app/v1/releases?limit=100";
export const storeApiUrl = "https://api.openarcbrowser.app/v1/releases/ios";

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
export function renderNotes(notes: string, { t }: Site = english): string {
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
  // A heading's systems hold for all that is under it.
  let only = "";
  const html = blocks
    .filter((block) => block.lines.length > 0)
    .map((block) => {
      if (block.kind === "heading") {
        only = forSystems(headingSystems(block.lines[0]));
        return `<h3${only}>${renderInline(block.lines[0])}</h3>`;
      }
      if (block.kind === "list") return `<ul${only}>${block.lines.map((item) => `<li>${renderInline(item)}</li>`).join("")}</ul>`;
      return `<p${only}>${renderInline(block.lines.join(" "))}</p>`;
    })
    .join("");
  return html || `<p>${escapeHTML(t("Fixes and improvements."))}</p>`;
}

function newestFirst(releases: Release[]): Release[] {
  return [...releases].sort((a, b) => Date.parse(b.publishedAt ?? "") - Date.parse(a.publishedAt ?? ""));
}

const stable = (releases: Release[]) => newestFirst(releases.filter(({ channel }) => channel === "stable"));

const isApk = ({ name }: ReleaseAsset) => /\.apk$/i.test(name);

/** Whether a release has the Android app alone, as most of its releases do. */
export function isAndroidOnly({ assets }: Release): boolean {
  return !!assets?.length && assets.every(isApk);
}

/** The newest stable release for computers, the "Latest" one: an Android release after it does not replace it. */
export function latestStable(releases: Release[]): Release | undefined {
  return stable(releases).find((release) => !isAndroidOnly(release));
}

/** The anchor of each stable release's entry on `/releases/`, by release id: the version (`0.5.11`) for its newest build,
 * else the version with the build (`0.5.11-28`). */
export function releaseAnchors(releases: Release[]): Map<number, string> {
  const seen = new Set<string>();
  return new Map(
    stable(releases).map((release) => {
      const { version, build } = versionOf(release);
      const isNewestOfVersion = !seen.has(version);
      seen.add(version);
      return [release.id, isNewestOfVersion ? version : `${version}-${build ?? release.id}`];
    }),
  );
}

/** Where a beta's notes are, for the page opened at a beta's anchor, as the app does on the Beta channel. */
export function betaAddress(releases: Release[], anchor: string): string | undefined {
  return newestFirst(releases).find((release) => {
    const { version, build } = versionOf(release);
    return release.channel === "beta" && (anchor === version || anchor === `${version}-${build}`);
  })?.htmlURL;
}

type Entry = {
  id: string;
  version: string;
  build: string | null;
  /** A second anchor, by build. */
  buildId: string | null;
  publishedAt: string | null;
  notes: string;
  /** The key of its translation. */
  tag: string;
  systems?: System[];
};

function renderEntry({ id, version, build, buildId, publishedAt, notes, tag, systems = [] }: Entry, isLatest: boolean, site: Site, translated: TranslatedNotes): string {
  const { language, t } = site;
  const date = formatDate(language, publishedAt, "long");
  const translation = translated[tag];
  const isTranslated = translation?.source === fingerprint(notes);
  const notesAttributes = isTranslated
    ? ` data-release="${escapeHTML(tag)}" data-source="${translation.source}"`
    : notes.trim() ? ' lang="en" dir="ltr"' : "";
  return `<article class="release" id="${escapeHTML(id)}"${forSystems(systems)} aria-labelledby="${escapeHTML(id)}-title">${
    buildId && buildId !== id ? `<span class="build-anchor" id="${escapeHTML(buildId)}"></span>` : ""
  }<header class="release-meta">${date ? `<time datetime="${escapeHTML(publishedAt ?? "")}">${date}</time>` : ""}<h2 id="${escapeHTML(
    id,
  )}-title"><a class="version-link" href="#${escapeHTML(id)}">${escapeHTML(version)}</a></h2><p class="release-build">${
    build ? escapeHTML(t("Build {number}", { number: build })) : ""
  }</p>${
    isLatest ? `<div class="badges"><span class="badge">${escapeHTML(t("Latest"))}</span></div>` : ""
  }</header><div class="release-notes"${notesAttributes}>${isTranslated ? translation.html : renderNotes(notes, site)}</div></article>`;
}

/** A platform's stable releases on GitHub, newest first, each under its version's anchor (`#0.5.11`, the newest build of
 * that version) and its build's (`#0.5.11-28`). A release for computers and Android at once is in both sections, in the
 * Android one as `#android-0.5.11`. */
export function renderReleases(
  releases: Release[], platform: "desktop" | "android", site: Site = english, translated: TranslatedNotes = {},
): string {
  const anchors = releaseAnchors(releases);
  return stable(releases)
    .filter((release) => (platform === "android" ? release.assets?.some(isApk) : !isAndroidOnly(release)))
    .map((release, index) => {
      const { version, build } = versionOf(release);
      const prefix = platform === "android" && !isAndroidOnly(release) ? "android-" : "";
      const entry = {
        id: prefix + (anchors.get(release.id) ?? version),
        version,
        build,
        buildId: build && `${prefix}${version}-${build}`,
        publishedAt: release.publishedAt,
        notes: release.notes,
        tag: release.tagName,
        systems: platform === "desktop" ? releaseSystems(release) : [],
      };
      return renderEntry(entry, index === 0, site, translated);
    })
    .join("");
}

/** What names an App Store version in the address and among the translations: `ios-0.6.0`. */
export const storeTag = ({ version }: Pick<StoreRelease, "version">) => `ios-${version}`;

/** The App Store's versions, newest first. */
export function renderStoreReleases(releases: StoreRelease[], site: Site = english, translated: TranslatedNotes = {}): string {
  return [...releases]
    .sort((a, b) => Date.parse(b.publishedAt) - Date.parse(a.publishedAt))
    .map(({ version, build = null, publishedAt, notes }, index) => {
      const tag = storeTag({ version });
      return renderEntry(
        { id: tag, version, build, buildId: build && `${tag}-${build}`, publishedAt, notes, tag }, index === 0, site, translated,
      );
    })
    .join("");
}
