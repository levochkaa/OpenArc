import type { ReactNode } from "react";
import { renderToStaticMarkup, renderToString } from "react-dom/server";
import App from "../src/App";
import { DownloadPage } from "../src/download/DownloadPage";
import { direction, type Language, languages, localPath } from "../src/i18n/languages";
import { createSite, SiteProvider, type Translate } from "../src/i18n/site";
import { PrivacyPage } from "../src/legal/PrivacyPage";
import { SupportPage } from "../src/legal/SupportPage";
import { TermsPage } from "../src/legal/TermsPage";
import { releasesToBundle } from "../src/releases/download";
import { ReleasesPage } from "../src/releases/ReleasesPage";
import { latestStable, type Release, renderNotes, type StoreRelease, storeTag } from "../src/releases/render";
import { fingerprint, type TranslatedNotes } from "../src/releases/translation";
import type { Notes } from "./notes";

const origin = "https://openarcbrowser.app";

/** The picture a shared link shows, `public/og-image.png`. X loads it only from a full address. */
const preview = { address: `${origin}/og-image.png`, width: 1200, height: 630 };

type Page = {
  title: (t: Translate) => string;
  description: (t: Translate) => string;
  body: (releases: Release[], notes: TranslatedNotes, store: StoreRelease[]) => ReactNode;
  /** `hydrated`: React runs in the browser too. `scripted`: a script changes the page. Both get the texts and releases. */
  kind: "hydrated" | "scripted" | "static";
};

/** Every page by its English address; `PATH/index.html` in `Website/` is its template. */
export const pages: Record<string, Page> = {
  "/": {
    title: (t) => t("OpenArc: the browser you loved, still open"),
    description: (t) =>
      t(`A free, open-source browser for Mac, Windows, Linux, iPhone, iPad and Android with the sidebar, Spaces and
        command bar you already know. Bring your bookmarks, tabs and history.`),
    body: () => <App />,
    kind: "hydrated",
  },
  "/download/": {
    title: (t) => t("Download OpenArc"),
    description: (t) => t("Download OpenArc for macOS, Windows, Linux, iPhone, iPad and Android."),
    body: () => <DownloadPage />,
    kind: "hydrated",
  },
  "/releases/": {
    title: (t) => t("What's new in OpenArc"),
    description: (t) => t("Every stable OpenArc release, newest first, with what changed and when."),
    body: (releases, notes, store) => <ReleasesPage releases={releases} store={store} notes={notes} />,
    kind: "scripted",
  },
  "/privacy/": {
    title: (t) => `${t("Privacy Policy")} - OpenArc`,
    description: (t) => t("What OpenArc collects, why, and how to have it deleted."),
    body: () => <PrivacyPage />,
    kind: "static",
  },
  "/terms/": {
    title: (t) => `${t("Terms of Use")} - OpenArc`,
    description: (t) => t("The terms for using OpenArc and its sync service."),
    body: () => <TermsPage />,
    kind: "static",
  },
  "/support/": {
    title: (t) => `${t("Support")} - OpenArc`,
    description: (t) => t("How to get help with OpenArc, report a problem or delete your account."),
    body: () => <SupportPage />,
    kind: "static",
  },
};

export type Translations = {
  strings: Partial<Record<Language, Record<string, string>>>;
  /** The texts a browser may need: those outside the static pages. */
  scriptedTexts: Set<string>;
  notes: Notes;
  /** `src/i18n/choose.js`. */
  chooseScript: string;
};

const attribute = (text: string) => text.replaceAll("&", "&amp;").replaceAll('"', "&quot;");
const json = (value: unknown) => JSON.stringify(value).replaceAll("<", "\\u003c");

/** A template filled for one language: its head, its texts and the page itself. */
export function renderPage(
  template: string,
  path: string,
  language: Language,
  { strings, scriptedTexts, notes, chooseScript }: Translations,
  releases: Release[] = [],
  store: StoreRelease[] = [],
): string {
  const page = pages[path];
  const texts = strings[language] ?? {};
  const site = createSite(language, path, texts);
  const translated: TranslatedNotes = Object.fromEntries(
    Object.entries(notes).flatMap(([tag, { en, [language]: text }]) =>
      text && language !== "en" ? [[tag, { source: fingerprint(en), html: renderNotes(text, site) }]] : [],
    ),
  );
  for (const release of store) {
    const text = release.translations?.[language];
    if (text) translated[storeTag(release)] = { source: fingerprint(release.notes), html: renderNotes(text, site) };
  }
  const link = (rel: string, code: Language, hreflang = "") =>
    `<link rel="${rel}"${hreflang && ` hreflang="${hreflang}"`} href="${origin}${localPath(code, path)}" />`;
  const title = attribute(page.title(site.t));
  const description = attribute(page.description(site.t));
  const previewText = [
    site.t("The browser you loved, still open."),
    site.t("OpenArc on Mac, iPad, iPhone and Android."),
  ].join(" ");
  const head = [
    `<script>${chooseScript.replace("LANGUAGES", json(languages))}</script>`,
    `<title>${title}</title>`,
    `<meta name="description" content="${description}" />`,
    link("canonical", language),
    ...languages.map((code) => link("alternate", code, code)),
    link("alternate", "en", "x-default"),
    '<meta property="og:type" content="website" />',
    `<meta property="og:url" content="${origin}${localPath(language, path)}" />`,
    `<meta property="og:title" content="${title}" />`,
    `<meta property="og:description" content="${description}" />`,
    `<meta property="og:image" content="${preview.address}" />`,
    `<meta property="og:image:width" content="${preview.width}" />`,
    `<meta property="og:image:height" content="${preview.height}" />`,
    `<meta property="og:image:alt" content="${attribute(previewText)}" />`,
    '<meta name="twitter:card" content="summary_large_image" />',
    `<meta name="twitter:title" content="${title}" />`,
    `<meta name="twitter:description" content="${description}" />`,
    `<meta name="twitter:image" content="${preview.address}" />`,
  ];
  if (page.kind !== "static") {
    const used = Object.fromEntries(Object.entries(texts).filter(([text]) => scriptedTexts.has(text)));
    head.push(
      // The main download button waits for a script to know the device.
      "<noscript><style>.is-pending { visibility: visible }</style></noscript>",
      `<script type="application/json" id="strings">${json(used)}</script>`,
      `<script type="application/json" id="download-assets">${json(releasesToBundle(releases))}</script>`,
    );
  }
  const latest = path === "/" ? latestStable(releases)?.tagName : undefined;
  if (latest && translated[latest]) {
    const saved = { source: translated[latest].source, notes: notes[latest][language] };
    head.push(`<script type="application/json" id="latest-notes">${json(saved)}</script>`);
  }
  const render = page.kind === "hydrated" ? renderToString : renderToStaticMarkup;
  const body = render(<SiteProvider value={site}>{page.body(releases, translated, store)}</SiteProvider>);
  return template
    .replace(
      '<html lang="en">',
      `<html lang="${language}" dir="${direction(language)}" data-language="${language}" data-path="${path}">`,
    )
    .replace("<!--head-->", () => head.join("\n    "))
    .replace("<!--page-->", () => body);
}
