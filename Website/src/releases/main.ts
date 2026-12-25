import { releaseUrl } from "./url";
import "./releases.css";
import { siteFromDocument } from "../i18n/site";
import {
  appStoreDevice, bundledDownloads, deviceArchitecture, isAndroid, isTouchFirst, localDownloadUrl, primaryDownload,
} from "./download";
import {
  betaAddress, isSystem, type Platform, platforms, type Release, type ReleasesResponse, releasesApiUrl, renderReleases,
  renderStoreReleases, storeApiUrl, type StoreRelease, storeTag, type System,
} from "./render";
import { translatedNotesIn } from "./translation";

const site = siteFromDocument();
const timeline = document.querySelector<HTMLElement>(".timeline");
const status = document.getElementById("release-status");
const translated = timeline ? translatedNotesIn(timeline) : {};
const failureNote = status?.innerHTML ?? "";

const section = (platform: Platform) => document.getElementById(platform);
const isEmpty = () => !timeline?.querySelector("article");
const addressed = () => decodeURIComponent(location.hash.slice(1));

/** The platform the address names, by itself (`#ios`, `#windows`) or with a release (`#0.5.12`), else the visitor's own. */
function platformToShow(): Platform | System {
  if (isSystem(addressed())) return addressed() as System;
  const named = document.getElementById(addressed())?.closest(".release-list")?.id as Platform | undefined;
  if (named) return named;
  if (appStoreDevice(navigator)) return "ios";
  return isAndroid(navigator.userAgent, isTouchFirst()) ? "android" : "desktop";
}

/** Shows one platform; one of the computers' systems leaves out what is not for it. */
function show(shown: Platform | System) {
  const platform = isSystem(shown) ? "desktop" : shown;
  for (const id of platforms) section(id)?.toggleAttribute("hidden", id !== platform);
  section("desktop")?.setAttribute("data-system", isSystem(shown) ? shown : "");
  for (const row of timeline?.querySelectorAll<HTMLElement>(".platforms") ?? []) {
    const isSystems = row.matches(".systems");
    if (isSystems) row.hidden = platform !== "desktop";
    for (const link of row.querySelectorAll("a")) {
      if (link.hash === `#${isSystems ? shown : platform}`) link.setAttribute("aria-current", "true");
      else link.removeAttribute("aria-current");
    }
  }
}

/** The entry the address names (`#0.5.12`), brought into view once the list holds it. */
function revealTarget() {
  const id = addressed();
  const target = document.getElementById(id);
  if (!target || target.matches(".release-list")) return;
  if (target.matches(":target")) {
    target.scrollIntoView({ block: "start" });
    return;
  }
  // `:target` matched nothing while the entry was missing: navigating to the fragment again, in place, applies it
  // and scrolls there.
  history.replaceState(history.state, "", location.pathname + location.search);
  location.replace(`#${encodeURIComponent(id)}`);
}

const architecture = deviceArchitecture(navigator);
async function updateDownload(releases: Release[]) {
  const link = document.querySelector<HTMLAnchorElement>(".topbar [data-download]");
  if (link) {
    const download = primaryDownload(
      releases, navigator.userAgent, await architecture, navigator.maxTouchPoints, isTouchFirst(),
    );
    link.href = releaseUrl(localDownloadUrl(site.language, download.url));
  }
}

/** Replaces the list built into the page only when releases or their notes changed since the upload. */
function renew(platform: "desktop" | "android", releases: Release[]): boolean {
  const list = section(platform);
  const template = document.createElement("template");
  template.innerHTML = renderReleases(releases, platform, site, translated);
  // Both sides as the browser writes them out.
  if (!list || template.innerHTML === list.innerHTML) return false;
  const ids = (root: ParentNode) => [...root.querySelectorAll("article")].map((article) => article.id).join(" ");
  const moved = ids(template.content) !== ids(list);
  list.replaceChildren(template.content);
  return moved;
}

/** Adds the App Store's version when it came out after the upload. The build has the older ones and the translations. */
async function refreshStore() {
  const list = section("ios");
  try {
    const response = await fetch(releaseUrl(storeApiUrl));
    if (!list || !response.ok) return;
    const { releases } = (await response.json()) as { releases: StoreRelease[] };
    const added = releases.filter((release) => !document.getElementById(storeTag(release)));
    if (!added.length) return;
    list.querySelector(".badges")?.remove();
    list.insertAdjacentHTML("afterbegin", renderStoreReleases(added, site));
    if (added.some((release) => storeTag(release) === addressed())) {
      show("ios");
      revealTarget();
    }
  } catch {
    // The versions built into the page stay.
  }
}

async function refresh() {
  try {
    const response = await fetch(releaseUrl(releasesApiUrl));
    if (!response.ok) throw new Error(`Release lookup failed with ${response.status}`);
    const payload = (await response.json()) as ReleasesResponse;
    void updateDownload(payload.releases);
    const anchor = addressed();
    const wasThere = !!document.getElementById(anchor);
    // The address's entry comes into view again when releases came or went.
    if (payload.releases.length && [renew("desktop", payload.releases), renew("android", payload.releases)].some(Boolean)) {
      if (!wasThere) show(platformToShow());
      revealTarget();
    }
    status?.setAttribute("hidden", "");
    const beta = anchor && !document.getElementById(anchor) && betaAddress(payload.releases, anchor);
    if (beta) location.replace(beta);
  } catch {
    // The list built into the page stays; without one, the note points to GitHub.
    if (isEmpty() && status) {
      status.innerHTML = failureNote;
      status.removeAttribute("hidden");
    }
  }
}

// A page built without the API shows a loading line until the list comes.
if (isEmpty() && status) {
  status.textContent = site.t("Loading release notes…");
  status.removeAttribute("hidden");
}
show(platformToShow());
timeline?.classList.remove("is-pending");
revealTarget();
timeline?.addEventListener("click", (event) => {
  const link = (event.target as Element).closest<HTMLAnchorElement>(".platforms a");
  if (!link || (event as MouseEvent).metaKey || (event as MouseEvent).ctrlKey || (event as MouseEvent).shiftKey) return;
  // The address keeps the choice, without a jump down to the list.
  event.preventDefault();
  history.replaceState(history.state, "", link.hash);
  show(link.hash.slice(1) as Platform | System);
});
addEventListener("hashchange", () => {
  show(platformToShow());
  revealTarget();
});
void updateDownload(bundledDownloads());
void refresh();
void refreshStore();
