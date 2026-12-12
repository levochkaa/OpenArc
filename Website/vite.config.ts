import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { type ReleasesResponse, releasesApiUrl, renderReleases } from "./src/releases/render";

/** Builds the release list into `/releases/` from the API, so the page shows it before its script runs; the page
 * fetches the list again and adds releases published since. `OPENARC_RELEASES_JSON` names a saved response instead.
 * A build without the API keeps the list empty and lets the page load it. */
declare const process: { env: Record<string, string | undefined> };

const page = (path: string) => decodeURIComponent(new URL(path, import.meta.url).pathname);

function releaseNotes(): Plugin {
  return {
    name: "openarc-release-notes",
    apply: "build",
    async transformIndexHtml(html, context) {
      if (!context.path.startsWith("/releases/")) return html;
      try {
        const source = process.env.OPENARC_RELEASES_JSON;
        const fs = "node:fs/promises";
        const payload: ReleasesResponse = source
          ? JSON.parse(await (await import(/* @vite-ignore */ fs)).readFile(source, "utf8"))
          : await (await fetch(releasesApiUrl)).json();
        return html.replace("<!--releases-->", renderReleases(payload.releases));
      } catch (error) {
        this.warn?.(`release notes not built in: ${error}`);
        return html;
      }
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
