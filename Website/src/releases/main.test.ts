import { readFileSync } from "node:fs";
import { join } from "node:path";
import { beforeEach, expect, it, vi } from "vitest";
import { readTranslations } from "../../build/catalog";
import { renderPage } from "../../build/pages";
import type { Release, StoreRelease } from "./render";

const file = (name: string) => ({ id: 1, name, contentType: "", size: 1, downloadCount: 0, downloadURL: `https://example.com/${name}` });
const release = (version: string, asset: string, publishedAt: string): Release => ({
  id: Number(version.replaceAll(".", "")), tagName: `v${version}-1`, name: "", channel: "stable", publishedAt, htmlURL: "",
  notes: `Notes of ${version}.`, assets: [file(asset)],
});
const releases = [
  release("0.6.4", "OpenArc-Android-0.6.4-1-arm64.apk", "2026-12-25T19:00:00Z"),
  release("0.6.2", "OpenArc.dmg", "2026-12-25T14:00:00Z"),
];
const store: StoreRelease[] = [{ version: "0.6.0", build: "38", publishedAt: "2026-12-23T07:00:00Z", notes: "Pinch." }];
const agents = {
  mac: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
  iPhone: "Mozilla/5.0 (iPhone; CPU iPhone OS 27_0 like Mac OS X)",
  android: "Mozilla/5.0 (Linux; Android 16; Pixel 10)",
};

async function open(agent: string, hash = "", inStore = store) {
  const template = readFileSync(join(import.meta.dirname, "../../releases/index.html"), "utf8");
  const page = new DOMParser().parseFromString(renderPage(template, "/releases/", "en", readTranslations(), releases, store), "text/html");
  document.documentElement.dataset.language = "en";
  document.documentElement.dataset.path = "/releases/";
  document.head.innerHTML = page.head.innerHTML;
  document.body.innerHTML = page.body.innerHTML;
  history.replaceState(null, "", `/releases/${hash}`);
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue(agent);
  vi.stubGlobal("fetch", vi.fn(async (url: string) => Response.json({ releases: url.endsWith("/ios") ? inStore : releases })));
  vi.resetModules();
  await import("./main");
  await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(2));
}

const shown = () => [...document.querySelectorAll(".release-list:not([hidden])")].map((list) => list.id);

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

it.each([
  [agents.mac, "", "desktop"],
  [agents.iPhone, "", "ios"],
  [agents.android, "", "android"],
  [agents.mac, "#ios", "ios"],
  [agents.iPhone, "#0.6.4", "android"],
  [agents.android, "#ios-0.6.0", "ios"],
])("opens at the visitor's platform, else at the one the address names: %s %s", async (agent, hash, platform) => {
  await open(agent, hash);
  expect(shown()).toEqual([platform]);
  expect(document.querySelector(".platforms [aria-current]")?.getAttribute("href")).toBe(`#${platform}`);
  expect(document.querySelector(".is-pending")).toBeNull();
});

it("keeps the chosen platform in the address", async () => {
  await open(agents.mac);
  document.querySelector<HTMLAnchorElement>('.platforms a[href="#android"]')!.click();
  expect(shown()).toEqual(["android"]);
  expect(location.hash).toBe("#android");
});

it("narrows the computers down to one system", async () => {
  await open(agents.mac, "#windows");
  const chosen = () => [...document.querySelectorAll(".platforms [aria-current]")].map((link) => link.getAttribute("href"));
  expect(shown()).toEqual(["desktop"]);
  expect(chosen()).toEqual(["#desktop", "#windows"]);
  expect(document.getElementById("desktop")?.dataset.system).toBe("windows");
  document.querySelector<HTMLAnchorElement>('.systems a[href="#desktop"]')!.click();
  expect(chosen()).toEqual(["#desktop", "#desktop"]);
  expect(document.getElementById("desktop")?.dataset.system).toBe("");
  document.querySelector<HTMLAnchorElement>('.platforms a[href="#ios"]')!.click();
  expect(document.querySelector<HTMLElement>(".systems")?.hidden).toBe(true);
});

it("adds the version the App Store got after the upload", async () => {
  await open(agents.iPhone, "", [{ version: "0.6.2", publishedAt: "2026-12-27T07:00:00Z", notes: "Folders." }]);
  const ids = () => [...document.querySelectorAll("#ios article")].map((article) => article.id);
  await vi.waitFor(() => expect(ids()).toEqual(["ios-0.6.2", "ios-0.6.0"]));
  expect(document.querySelectorAll("#ios .badge")).toHaveLength(1);
  expect(document.querySelector("#ios article .badge")).not.toBeNull();
});
