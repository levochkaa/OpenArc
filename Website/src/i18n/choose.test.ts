import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { readTranslations } from "../../build/catalog";
import { languages } from "./languages";

const script = readTranslations().chooseScript.replace("LANGUAGES", JSON.stringify(languages));

const stored = new Map<string, string>();
const storage = {
  getItem: (key: string) => stored.get(key) ?? null,
  setItem: (key: string, value: string) => void stored.set(key, value),
};

/** Runs the script on a page and gives the address it opens instead. */
function visit(address: string, { browser = ["en-US"], referrer = "", page = "en" } = {}) {
  const url = new URL(address, "https://openarcbrowser.app");
  const replace = vi.fn();
  document.documentElement.dataset.language = page;
  const { origin, pathname, search, hash } = url;
  const visited = { documentElement: document.documentElement, referrer, addEventListener: document.addEventListener.bind(document) };
  new Function("location", "navigator", "document", "localStorage", script)(
    { origin, pathname, search, hash, replace },
    { languages: browser, language: browser[0] },
    visited,
    storage,
  );
  return replace.mock.calls[0]?.[0];
}

beforeEach(() => stored.clear());
afterEach(() => {
  document.body.innerHTML = "";
  document.documentElement.removeAttribute("style");
});

it.each([
  [["de-AT", "en"], "/de/"],
  [["en-US", "de"], undefined],
  [["en-GB"], "/en-GB/"],
  [["xx", "ru-RU"], "/ru/"],
  [["pt"], "/pt-BR/"],
  [["pt-PT"], "/pt-PT/"],
  [["zh-TW"], "/zh-Hant/"],
  [["zh-CN"], "/zh-Hans/"],
  [["no"], "/nb/"],
  [["xx"], undefined],
])("opens the site for %j at %s", (browser, address) => {
  expect(visit("/", { browser })).toBe(address);
});

it("keeps the page, its query and its anchor", () => {
  expect(visit("/releases/?a=1#0.6.1", { browser: ["ru"] })).toBe("/ru/releases/?a=1#0.6.1");
});

it("puts the visitor's choice before the browser's languages", () => {
  stored.set("openarc-language", "fr");
  expect(visit("/", { browser: ["ru"] })).toBe("/fr/");
  stored.set("openarc-language", "en");
  expect(visit("/", { browser: ["ru"] })).toBeUndefined();
});

it("leaves an address with a language, and a link to the English text, as they are", () => {
  expect(visit("/de/", { browser: ["ru"], page: "de" })).toBeUndefined();
  const referrer = "https://openarcbrowser.app/ru/privacy/";
  expect(visit("/privacy/", { browser: ["ru"], referrer })).toBeUndefined();
  expect(visit("/privacy/", { browser: ["ru"], referrer: "https://example.com/ru/" })).toBe("/ru/privacy/");
});

it("remembers the language a visitor picks", () => {
  visit("/");
  document.body.innerHTML = '<a data-language="ja" href="/ja/"><bdi>日本語</bdi></a>';
  const link = document.querySelector("a")!;
  link.addEventListener("click", (event) => event.preventDefault());
  link.querySelector("bdi")!.click();
  expect(stored.get("openarc-language")).toBe("ja");
});
