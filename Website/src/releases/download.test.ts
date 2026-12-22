import { expect, it } from "vitest";
import { desktopDownloads, primaryDownload } from "./download";
import type { Release } from "./render";

const releases = ["beta", "stable"].map((channel) => ({
  channel,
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
