import { describe, expect, it } from "vitest";
import {
  androidDownload, desktopDownloads, deviceArchitecture, downloadGroups, isAndroid, latestMacDownload, primaryDownload, releasesToBundle,
} from "./download";
import type { Release } from "./render";

const releases = ["beta", "stable"].map((channel) => ({
  channel,
  tagName: "v1.4.0-9",
  assets: ["-x64-setup.exe", "-arm64-setup.exe", "-x86_64.AppImage.zsync", "-x86_64.AppImage", "_amd64.deb", ".x86_64.rpm", ".dmg"]
    .map((suffix) => ({ name: "OpenArc" + suffix, contentType: "application/octet-stream", downloadURL: channel + suffix })),
})) as Release[];

it("offers stable installers and ignores update metadata", () => {
  expect(desktopDownloads(releases).map((item) => item.url)).toEqual([
    "stable-x64-setup.exe", "stable-arm64-setup.exe", "stable-x86_64.AppImage", "stable_amd64.deb", "stable.x86_64.rpm",
  ]);
  expect(primaryDownload(releases, "Windows NT 10.0; Win64; x64").label).toBe("Windows x64");
  expect(primaryDownload(releases, "Windows ARM64").label).toBe("Windows ARM64");
  expect(primaryDownload(releases, "X11; Linux x86_64").label).toBe("Linux AppImage");
  expect(primaryDownload(releases, "Macintosh").url).toBe("stable.dmg");
});

it("offers the default edition of releases that carry several", () => {
  const names = ["Full", "Chrome", "Ladybird", "WebView2"].map((title) => `OpenArc-Windows-${title}-0.6.1-41-x64-setup.exe`)
    .concat(["Full", "Chrome", "WebKitGTK"].map((title) => `OpenArc-Linux-${title}-0.6.1-41-x86_64.AppImage`))
    .concat(["openarc-full_0.6.1.41-1_amd64.deb", "openarc_0.6.1.41-1_amd64.deb"])
    .concat(["openarc-ladybird-0.6.1.41-1.x86_64.rpm", "openarc-0.6.1.41-1.x86_64.rpm"]);
  const editions = [{ channel: "stable", tagName: "v0.6.1-41", assets: names.map((name) => ({ name, downloadURL: name })) }] as Release[];
  expect(desktopDownloads(editions).map((item) => item.url)).toEqual([
    "OpenArc-Windows-Chrome-0.6.1-41-x64-setup.exe", "OpenArc-Linux-Chrome-0.6.1-41-x86_64.AppImage",
    "openarc_0.6.1.41-1_amd64.deb", "openarc-0.6.1.41-1.x86_64.rpm",
  ]);
});

it("prefers the native CPU even with a reduced Windows user agent", async () => {
  const userAgent = "Windows NT 10.0; Win64; x64";
  const architecture = await deviceArchitecture({
    userAgent, userAgentData: { getHighEntropyValues: async () => ({ architecture: "arm" }) },
  });
  expect(primaryDownload(releases, userAgent, architecture).url).toBe("stable-arm64-setup.exe");
  const fallback = await deviceArchitecture({
    userAgent, userAgentData: { getHighEntropyValues: async () => { throw new Error("disabled"); } },
  });
  expect(primaryDownload(releases, userAgent, fallback).url).toBe("stable-x64-setup.exe");
});

it("offers each Mac its own build, then the universal one", async () => {
  const assets = ["Full-0.6.1-41-arm64", "Chrome-0.6.1-41", "Chrome-0.6.1-41-x64", "Chrome-0.6.1-41-arm64"]
    .map((name) => ({ name: `OpenArc-${name}.dmg`, contentType: "", downloadURL: name }));
  const split = { ...releases[1], tagName: "v0.6.1-41", assets } as Release;
  expect(downloadGroups([split, releases[1]])[0].items.map(({ label, url }) => [label, url])).toEqual([
    ["Apple silicon", "Chrome-0.6.1-41-arm64"], ["Intel", "Chrome-0.6.1-41-x64"], ["Universal", "Chrome-0.6.1-41"],
  ]);
  expect(downloadGroups([releases[1]])[0].items.map(({ label }) => label)).toEqual(["Apple silicon & Intel"]);

  const mac = { userAgent: "Macintosh; Intel Mac OS X 10_15_7" };
  const offer = async (nav: Parameters<typeof deviceArchitecture>[0], formats: string[]) =>
    primaryDownload([split], nav.userAgent, await deviceArchitecture(nav, () => formats));
  const apple = { label: "macOS", url: "Chrome-0.6.1-41-arm64" };
  const intel = { label: "Intel Mac", url: "Chrome-0.6.1-41-x64" };
  const universal = { label: "macOS", url: "Chrome-0.6.1-41" };
  const chromium = (architecture: string) => ({ ...mac, userAgentData: { getHighEntropyValues: async () => ({ architecture }) } });
  expect(await offer(chromium("arm"), [])).toEqual(apple);
  expect(await offer(chromium("x86"), [])).toEqual(intel);
  expect(await offer(mac, ["WEBGL_compressed_texture_s3tc", "WEBGL_compressed_texture_astc"])).toEqual(apple);
  expect(await offer(mac, ["WEBGL_compressed_texture_s3tc"])).toEqual(universal);
  expect(await offer(mac, [])).toEqual(universal);
  expect(primaryDownload([releases[1]], mac.userAgent, "x86")).toEqual({ label: "macOS", url: "stable.dmg" });
});

it("does not pick an incompatible installer and handles desktop-mode iPads", () => {
  for (const ua of ["Linux aarch64", "Linux; Android", "CrOS"]) {
    expect(primaryDownload(releases, ua).url).toBe("/download/");
  }
  expect(primaryDownload(releases, "Linux x86_64", "arm").url).toBe("/download/");
  expect(primaryDownload(releases, "Macintosh", "", 5).url).toContain("apps.apple.com");
  expect(primaryDownload(releases, "iPhone").url).toContain("apps.apple.com");
});

it("groups the installers by platform with each one's own version", () => {
  const older = { ...releases[1], tagName: "v1.3.0-8" };
  const newer = { ...releases[1], assets: releases[1].assets?.filter(({ name }) => !name.endsWith(".dmg")) };
  expect(downloadGroups([newer, older]).map(({ platform, version, items }) => [platform, version, items.length])).toEqual([
    ["macOS", "1.3.0", 1], ["Windows", "1.4.0", 2], ["Linux x64", "1.4.0", 3],
  ]);
  expect(downloadGroups([])).toEqual([]);
});

describe("the Android APK", () => {
  const android = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 Chrome/160.0.0.0 Mobile Safari/537.36";
  const tablet = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/160.0.0.0 Safari/537.36";
  // The API that serves the first beta still files an APK under macOS.
  const withApk = (build: number, platform = "macos") => ({
    channel: "beta",
    tagName: `v0.6.2-${build}`,
    assets: [{
      name: `OpenArc-Android-0.6.2-${build}-arm64.apk`, contentType: "application/vnd.android.package-archive",
      downloadURL: `apk-${build}`, size: 213_295_736, platform,
    }],
  }) as unknown as Release;
  const published = [releases[0], withApk(43, "android"), withApk(42), releases[1]];

  it("comes from the newest release that has one, a beta included", () => {
    expect(androidDownload(published)).toEqual({
      label: "arm64 APK", url: "apk-43", size: 213_295_736, version: "0.6.2", isBeta: true,
    });
    expect(androidDownload([{ ...withApk(44), channel: "stable" }])?.isBeta).toBe(false);
    expect(androidDownload(releases)).toBeNull();
  });

  it("is the main download on Android, tablets that ask for desktop sites included", () => {
    expect(primaryDownload(published, android)).toEqual({ label: "Android", url: "apk-43" });
    expect(primaryDownload(published, tablet, "x86", 5, true)).toEqual({ label: "Android", url: "apk-43" });
    expect(primaryDownload(releases, android)).toEqual({ label: "", url: "/download/" });
    expect(primaryDownload(published, tablet, "x86", 5).label).toBe("Linux AppImage");
    expect(isAndroid("Windows NT 10.0; Win64; x64", true)).toBe(false);
  });

  it("is never offered to a computer", () => {
    expect(latestMacDownload([withApk(42), releases[1]])).toBe("stable.dmg");
    expect(latestMacDownload([{ ...withApk(42), channel: "stable" }, releases[1]])).toBe("stable.dmg");
    expect(downloadGroups(published)).toEqual(downloadGroups(releases));
  });

  it("is built into the page beside the stable installers, without the rest of its release", () => {
    const beta = withApk(43);
    beta.assets?.push({ ...beta.assets[0], name: "OpenArc-Windows-0.6.2-43-x64-setup.exe", downloadURL: "beta.exe" });
    const bundled = releasesToBundle([releases[0], beta, withApk(42), releases[1]]);
    expect(bundled.map(({ assets }) => assets?.map(({ downloadURL }) => downloadURL))).toEqual([
      ["apk-43"],
      ["stable-x64-setup.exe", "stable-arm64-setup.exe", "stable-x86_64.AppImage", "stable_amd64.deb", "stable.x86_64.rpm"],
    ]);
    expect(androidDownload(bundled)?.url).toBe("apk-43");
  });
});
