import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { languages, localPath } from "../src/i18n/languages";
import type { Release } from "../src/releases/render";
import { readTranslations } from "./catalog";
import { pages, renderPage } from "./pages";

const translations = readTranslations();
const website = join(import.meta.dirname, "..");
const template = (path: string) => readFileSync(join(website, path.slice(1), "index.html"), "utf8");
const open = (path: string, language: (typeof languages)[number]) =>
  new DOMParser().parseFromString(renderPage(template(path), path, language, translations), "text/html");

it.each(Object.keys(pages))("writes %s in every language", (path) => {
  const titles = new Set<string>();
  for (const language of languages) {
    const page = open(path, language);
    expect(page.documentElement.lang).toBe(language);
    expect(page.documentElement.dir).toBe(["ar", "he", "ur"].includes(language) ? "rtl" : "ltr");
    const address = `https://openarcbrowser.app${localPath(language, path)}`;
    expect(page.querySelector('link[rel="canonical"]')?.getAttribute("href")).toBe(address);
    expect(page.querySelector(`link[hreflang="${language}"]`)?.getAttribute("href")).toBe(address);
    expect(page.querySelectorAll('link[rel="alternate"][hreflang]')).toHaveLength(languages.length + 1);
    expect(page.querySelector('link[hreflang="x-default"]')?.getAttribute("href")).toBe(
      `https://openarcbrowser.app${path}`,
    );
    expect(page.querySelectorAll("h1")).toHaveLength(1);
    expect(page.querySelector('meta[name="description"]')?.getAttribute("content")).toBeTruthy();
    expect(page.querySelectorAll("a[data-language]")).toHaveLength(languages.length);
    titles.add(page.title);
    // A link inside the site stays in the page's language; the languages, files and the English original do not.
    for (const link of page.querySelectorAll<HTMLAnchorElement>('body a[href^="/"]:not([data-language], [hreflang])')) {
      const target = link.getAttribute("href")!.split("#")[0];
      if (/\.\w+$/.test(target)) continue;
      expect(target.startsWith(localPath(language, "/")), `${language} ${target}`).toBe(true);
    }
  }
  expect(titles.size).toBeGreaterThan(20);
});

it.each(Object.keys(pages))("gives links to %s a large preview in every language", (path) => {
  const alts = new Set<string>();
  for (const language of languages) {
    const page = open(path, language);
    const meta = (name: string) => {
      const found = page.head.querySelectorAll(`meta[property="${name}"], meta[name="${name}"]`);
      expect(found, `${language} ${name}`).toHaveLength(1);
      return found[0].getAttribute("content");
    };
    expect(meta("og:type")).toBe("website");
    expect(meta("og:url")).toBe(page.querySelector('link[rel="canonical"]')?.getAttribute("href"));
    expect(meta("twitter:card")).toBe("summary_large_image");
    for (const site of ["og", "twitter"]) {
      expect(meta(`${site}:title`)).toBe(page.title);
      expect(meta(`${site}:description`)).toBe(meta("description"));
      expect(meta(`${site}:image`)).toBe("https://openarcbrowser.app/og-image.png");
    }
    // The size in a PNG's header.
    const image = readFileSync(join(website, "public/og-image.png"));
    expect(meta("og:image:width")).toBe(String(image.readUInt32BE(16)));
    expect(meta("og:image:height")).toBe(String(image.readUInt32BE(20)));
    alts.add(meta("og:image:alt")!);
  }
  expect(alts.size).toBeGreaterThan(40);
});

it("keeps the English addresses", () => {
  expect(Object.keys(pages).map((path) => localPath("en", path))).toEqual(Object.keys(pages));
  expect(localPath("zh-Hans", "/download/")).toBe("/zh-Hans/download/");
});

it("says that the English privacy policy and terms prevail, on their translations alone", () => {
  for (const path of ["/privacy/", "/terms/"]) {
    expect(open(path, "en").querySelector(".notice")).toBeNull();
    expect(open(path, "de").querySelector(".notice a")?.getAttribute("href")).toBe(path);
  }
  expect(open("/support/", "de").querySelector(".notice")).toBeNull();
});

it("keeps shortcuts in order between right-to-left words", () => {
  const page = open("/", "ar");
  expect(page.body.textContent).toContain("\u200e⌘T");
  for (const caption of page.querySelectorAll("figcaption")) expect(caption.getAttribute("dir")).toBe("auto");
});

it("puts translated release notes on the releases page and in the landing page's card", () => {
  const [tag, { en, de }] = Object.entries(translations.notes)[0];
  const release: Release = {
    id: 1, tagName: tag, name: "OpenArc", channel: "stable",
    publishedAt: "2026-12-20T10:00:00Z", htmlURL: "", notes: en,
  };
  const built = (path: string, language: (typeof languages)[number]) =>
    new DOMParser().parseFromString(
      renderPage(template(path), path, language, translations, [release]), "text/html",
    );
  const notes = built("/releases/", "de").querySelector<HTMLElement>(".release-notes")!;
  expect(notes.dataset.release).toBe(tag);
  expect(notes.textContent).toContain(de.split("\n")[0]);
  expect(JSON.parse(built("/", "de").getElementById("latest-notes")!.textContent!).notes).toBe(de);
  for (const language of ["en", "en-GB"] as const) {
    expect(built("/releases/", language).querySelector(".release-notes")?.textContent).toContain(en.split("\n")[0]);
    expect(built("/", language).getElementById("latest-notes")).toBeNull();
  }
});
