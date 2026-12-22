import react from "@vitejs/plugin-react";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { defineConfig, type Plugin } from "vite";
import { Topbar } from "./src/Topbar";
import { latestMacDownload } from "./src/releases/download";
import { type ReleasesResponse, releasesApiUrl, renderReleases } from "./src/releases/render";

declare const process: { env: Record<string, string | undefined> };

const page = (path: string) => decodeURIComponent(new URL(path, import.meta.url).pathname);

function withTopbar(html: string, releases: ReleasesResponse["releases"]) {
  const downloadUrl = latestMacDownload(releases);
  return html.replace("<!--topbar-->", () => renderToStaticMarkup(createElement(Topbar, { downloadUrl, onReleases: true })));
}

/** Builds the release list into `/releases/` from the API, so the page shows it before its script runs; the page
 * fetches the list again and adds releases published since. `OPENARC_RELEASES_JSON` names a saved response instead.
 * A build without the API keeps the list empty and lets the page load it. */
function releaseNotes(): Plugin {
  return {
    name: "openarc-release-notes",
    // Embed the same navigation as the landing page, including when JavaScript is off.
    async transformIndexHtml(html, context) {
      const notesPage = context.path.startsWith("/releases/");
      if (!notesPage && !process.env.OPENARC_RELEASES_JSON) return html;
      let releases: ReleasesResponse["releases"] = [];
      if (context.server) return notesPage ? withTopbar(html, releases) : html;
      try {
        const source = process.env.OPENARC_RELEASES_JSON;
        const fs = "node:fs/promises";
        const payload: ReleasesResponse = source
          ? JSON.parse(await (await import(/* @vite-ignore */ fs)).readFile(source, "utf8"))
          : await (await fetch(releasesApiUrl)).json();
        html = html.replace("<!--releases-->", () => renderReleases(payload.releases));
        releases = payload.releases;
        const installers = releases.filter((r) => r.channel === "stable").slice(0, 3).map((r) => ({
          ...r, notes: "", assets: r.assets?.filter((a) =>
            /\.(exe|AppImage|deb|rpm)$/i.test(a.name) || (a.edition === "chrome" && /\.dmg$/i.test(a.name)),
          ),
        }));
        const data = JSON.stringify(installers).replaceAll("<", "\\u003c");
        html = html.replace("</head>", () => `<script type="application/json" id="download-assets">${data}</script></head>`);
      } catch (error) {
        this.warn?.(`release notes not built in: ${error}`);
      }
      return notesPage ? withTopbar(html, releases) : html;
    },
  };
}

export default defineConfig({
  plugins: [react(), releaseNotes()],
  build: {
    rollupOptions: {
      input: {
        main: page("./index.html"),
        releases: page("./releases/index.html"),
        download: page("./download/index.html"),
      },
    },
  },
});
