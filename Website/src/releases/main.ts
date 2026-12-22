import { releaseUrl } from "./url";
import "./releases.css";
import { primaryDownload } from "./download";
import { type ReleasesResponse, releasesApiUrl, renderReleases } from "./render";

const list = document.getElementById("release-list");
const status = document.getElementById("release-status");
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

async function refresh() {
  if (!list) return;
  try {
    const response = await fetch(releaseUrl(releasesApiUrl));
    if (!response.ok) throw new Error(`Release lookup failed with ${response.status}`);
    const payload = (await response.json()) as ReleasesResponse;
    const download = document.querySelector<HTMLAnchorElement>(".topbar [data-download]");
    if (download) download.href = releaseUrl(primaryDownload(payload.releases, navigator.userAgent).url);
    const html = renderReleases(payload.releases);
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
  status.textContent = "Loading release notes…";
  status.removeAttribute("hidden");
}
revealTarget();
void refresh();
