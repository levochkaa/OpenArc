import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { catalogProblems, readTranslations } from "./build/catalog";
import { pages, renderPage } from "./build/pages";
import { type Language, languages, localPath } from "./src/i18n/languages";
import { fingerprint } from "./src/releases/translation";
import { type Release, type ReleasesResponse, releasesApiUrl } from "./src/releases/render";

const root = import.meta.dirname;
const paths = Object.keys(pages);
const file = (path: string) => `${path.slice(1)}index.html`;

/** The releases built into the pages, so they show before a script runs; the pages fetch the list again and add
 * releases published since. `OPENARC_RELEASES_JSON` names a saved response instead of the API. */
async function readReleases(): Promise<Release[]> {
  const saved = process.env.OPENARC_RELEASES_JSON;
  const payload: ReleasesResponse = saved
    ? JSON.parse(await readFile(saved, "utf8"))
    : await (await fetch(releasesApiUrl)).json();
  return payload.releases;
}

/** Writes every page in every language: from the built templates into `dist`, or as the dev server serves them. */
function languagePages(): Plugin {
  let outDir = "";
  return {
    name: "openarc-language-pages",
    configResolved(config) {
      outDir = join(root, config.build.outDir);
    },
    buildStart() {
      const problems = this.meta.watchMode ? [] : catalogProblems();
      if (problems.length) {
        const rest = problems.length > 40 ? `\n…and ${problems.length - 40} more` : "";
        this.error(`the website's texts are incomplete (README.md, "Languages"):\n${problems.slice(0, 40).join("\n")}${rest}`);
      }
    },
    configureServer(server) {
      server.middlewares.use((request, _response, next) => {
        const language = request.url?.split("/")[1] as Language;
        if (languages.includes(language)) request.url = request.url!.slice(language.length + 1);
        next();
      });
    },
    transformIndexHtml(html, { originalUrl, server }) {
      if (!server) return html;
      const [, first, ...rest] = (originalUrl ?? "/").split(/[?#]/)[0].split("/");
      const isLanguage = languages.includes(first as Language);
      const path = `/${(isLanguage ? rest : [first, ...rest]).join("/")}`.replace(/index\.html$/, "");
      return renderPage(html, path, isLanguage ? (first as Language) : "en", readTranslations());
    },
    async writeBundle() {
      if (this.meta.watchMode) return;
      let releases: Release[] = [];
      try {
        releases = await readReleases();
      } catch (error) {
        this.warn(`release notes not built in: ${error}`);
      }
      const translations = readTranslations();
      const latest = releases.find(({ isLatestStable }) => isLatestStable);
      const source = latest && translations.notes[latest.tagName]?.en;
      if (latest && (!source || fingerprint(source) !== fingerprint(latest.notes))) {
        this.warn(`the notes of ${latest.tagName} show in English: translate them in notes/ (README.md, "Languages")`);
      }
      for (const path of paths) {
        const template = await readFile(join(outDir, file(path)), "utf8");
        for (const language of languages) {
          const target = join(outDir, file(localPath(language, path)));
          await mkdir(dirname(target), { recursive: true });
          await writeFile(target, renderPage(template, path, language, translations, releases));
        }
      }
    },
  };
}

export default defineConfig({
  plugins: [react(), languagePages()],
  build: { rollupOptions: { input: paths.map((path) => join(root, file(path))) } },
});
