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
      if (!context.path.startsWith("/releases/")) return html;
      let releases: ReleasesResponse["releases"] = [];
      if (context.server) return withTopbar(html, releases);
      try {
        const source = process.env.OPENARC_RELEASES_JSON;
        const fs = "node:fs/promises";
        const payload: ReleasesResponse = source
          ? JSON.parse(await (await import(/* @vite-ignore */ fs)).readFile(source, "utf8"))
          : await (await fetch(releasesApiUrl)).json();
        html = html.replace("<!--releases-->", () => renderReleases(payload.releases));
        releases = payload.releases;
      } catch (error) {
        this.warn?.(`release notes not built in: ${error}`);
      }
      return withTopbar(html, releases);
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
      },
    },
  },
});
