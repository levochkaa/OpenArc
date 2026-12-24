import { releaseUrl } from "./url";
import "./releases.css";
import { siteFromDocument } from "../i18n/site";
import { bundledDownloads, deviceArchitecture, isTouchFirst, localDownloadUrl, primaryDownload } from "./download";
import { betaAddress, type Release, type ReleasesResponse, releasesApiUrl, renderReleases } from "./render";
import { translatedNotesIn } from "./translation";

const site = siteFromDocument();
const list = document.getElementById("release-list");
const status = document.getElementById("release-status");
const translated = list ? translatedNotesIn(list) : {};
const failureNote = status?.innerHTML ?? "";

/** The entry the address names (`#0.5.12`), brought into view once the list holds it. */
function revealTarget() {
  const id = decodeURIComponent(location.hash.slice(1));
  const target = id ? document.getElementById(id) : null;
  if (!target) return;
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

async function refresh() {
  if (!list) return;
  try {
    const response = await fetch(releaseUrl(releasesApiUrl));
    if (!response.ok) throw new Error(`Release lookup failed with ${response.status}`);
    const payload = (await response.json()) as ReleasesResponse;
    void updateDownload(payload.releases);
    const html = renderReleases(payload.releases, site, translated);
    const template = document.createElement("template");
    template.innerHTML = html;
    const ids = (root: ParentNode) => [...root.querySelectorAll("article")].map((article) => article.id).join(" ");
    // The list built into the page is replaced only when releases or their notes changed since the upload, both
    // sides as the browser writes them out; the address's entry comes into view again when releases came or went.
    if (html && template.innerHTML !== list.innerHTML) {
      const moved = ids(template.content) !== ids(list);
      list.replaceChildren(template.content);
      if (moved) revealTarget();
    }
    status?.setAttribute("hidden", "");
    const anchor = decodeURIComponent(location.hash.slice(1));
    const beta = anchor && !document.getElementById(anchor) && betaAddress(payload.releases, anchor);
    if (beta) location.replace(beta);
  } catch {
    // The list built into the page stays; without one, the note points to GitHub.
    if (!list.children.length && status) {
      status.innerHTML = failureNote;
      status.removeAttribute("hidden");
    }
  }
}

// A page built without the API shows a loading line until the list comes.
if (list && !list.children.length && status) {
  status.textContent = site.t("Loading release notes…");
  status.removeAttribute("hidden");
}
revealTarget();
void updateDownload(bundledDownloads());
void refresh();
