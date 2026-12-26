import { type Language, localPath } from "../i18n/languages";
import { isAndroidOnly, type Release, type ReleaseAsset } from "./render";

export const appStoreUrl = "https://apps.apple.com/app/openarc/id6832347016";

/** Not `/downloads/`: the site proxies that path to the API, which serves release files there. */
export const downloadPageUrl = "/download/";

/** A download's address; the download page, given where no file fits the device, in the page's language. */
export function localDownloadUrl(language: Language, url: string): string {
  return url === downloadPageUrl ? localPath(language, url) : url;
}

const ancillaryAssetNamePattern = /(^|[.\-_\s])(blockmap|checksum|checksums|debug|dsym|manifest|metadata|sha256|sha512|signature|symbols?)([.\-_\s]|$)/i;

/** The engines an installer comes with (docs/releasing.md, "Editions"). Chrome is what every button downloads; the
 * download page has the others behind a choice. */
export const editions = ["chrome", "ladybird", "webkit", "full"] as const;
export type Edition = (typeof editions)[number];

type MacProcessor = "Apple silicon" | "Intel";

/** The processor a Mac file is for, from its name; null for a universal build. */
function macProcessor({ name }: ReleaseAsset): MacProcessor | null {
  if (/-arm64\.\w+$/i.test(name)) return "Apple silicon";
  return /-x64\.\w+$/i.test(name) ? "Intel" : null;
}

// A newer stable release may contain only Windows or Linux installers.
function latestMacInstallers(releases: Release[], edition: Edition = "chrome") {
  for (const release of releases) {
    if (release.channel !== "stable") continue;
    const installers = (["Apple silicon", "Intel", null] as const).flatMap((processor) => {
      const asset = getPrimaryMacOSAsset((release.assets ?? []).filter((candidate) => macProcessor(candidate) === processor), edition);
      return asset ? [{ label: processor ?? "Universal", release, asset }] : [];
    });
    // Before 0.6.0 the universal build was the only one.
    if (installers.length === 1 && installers[0].label === "Universal") installers[0].label = "Apple silicon & Intel";
    if (installers.length) return installers;
  }
  return [];
}

/** The build for a processor, or without one the universal build, which moves to the Mac's own with its first update. */
export function latestMacDownload(
  releases: Release[], processor: MacProcessor | "Universal" = "Universal", edition: Edition = "chrome",
) {
  const installers = latestMacInstallers(releases, edition);
  const installer = installers.find(({ label }) => label === processor) ?? installers[0];
  return installer?.asset.downloadURL ?? "https://github.com/levochkaa/OpenArc/releases/latest";
}

function getPrimaryMacOSAsset(assets: ReleaseAsset[], edition: Edition) {
  let primaryAsset: ReleaseAsset | undefined;
  let primaryAssetScore = 0;

  assets.forEach((asset) => {
    const score = macOSAssetScore(asset, edition);
    if (score > primaryAssetScore) {
      primaryAsset = asset;
      primaryAssetScore = score;
    }
  });

  return primaryAsset;
}

function macOSAssetScore(asset: ReleaseAsset, edition: Edition) {
  const assetName = asset.name.toLowerCase();
  const contentType = asset.contentType.toLowerCase();

  if (
    (asset.platform && asset.platform !== "macos") ||
    /^openarc-(windows|linux|cef)-/.test(assetName) ||
    (asset.edition ?? namedEdition(asset.name)) !== edition ||
    ancillaryAssetNamePattern.test(assetName)
  ) {
    return 0;
  }

  if (assetName.endsWith(".dmg") || contentType === "application/x-apple-diskimage") {
    return 40;
  }

  if (assetName.endsWith(".pkg") || assetName.endsWith(".mpkg")) {
    return 30;
  }

  if (assetName.endsWith(".zip") || contentType === "application/zip") {
    return 20;
  }

  if (/\.(tar\.gz|tar\.xz|tar\.bz2|tgz|txz|tbz2)$/.test(assetName)) {
    return 10;
  }

  return 0;
}

// Keep the download buttons functional before the live API answers, or if it is offline.
export function bundledDownloads(): Release[] {
  const data = document.getElementById("download-assets")?.textContent;
  return data ? JSON.parse(data) : [];
}

const packages = [
  ["Windows", "x64", /-x64-setup\.exe$/i],
  ["Windows", "ARM64", /-arm64-setup\.exe$/i],
  ["Linux x64", "AppImage", /-x86_64\.AppImage$/i],
  ["Linux x64", "Debian / Ubuntu (.deb)", /_amd64\.deb$/i],
  ["Linux x64", "Fedora (.rpm)", /\.x86_64\.rpm$/i],
] as const;

/** The edition in a file's name; the default one's packages, and files from before editions, name none. */
function namedEdition(name: string): Edition {
  const title = /^OpenArc-((Windows|Linux)-)?(full|ladybird|webkit|webview2|webkitgtk)[-_]/i.exec(name)?.[3].toLowerCase();
  if (title === "full" || title === "ladybird") return title;
  return title ? "webkit" : "chrome";
}

export function desktopDownloads(releases: Release[], edition: Edition = "chrome") {
  const stable = releases
    .filter((release) => release.channel === "stable")
    .flatMap((release) => (release.assets ?? []).map((asset) => ({ release, asset })));
  return packages.flatMap(([platform, label, pattern]) => {
    const found = stable.find(({ asset }) => pattern.test(asset.name) && namedEdition(asset.name) === edition);
    return found ? [{ platform, label, url: found.asset.downloadURL, size: found.asset.size }] : [];
  });
}

/** The newest stable installers by platform, for the download page; a platform without one is left out. */
export function downloadGroups(releases: Release[], edition: Edition = "chrome") {
  const installers = [
    ...latestMacInstallers(releases, edition).map(({ label, asset }) => ({
      platform: "macOS",
      label,
      url: asset.downloadURL,
      size: asset.size,
    })),
    ...desktopDownloads(releases, edition),
  ];
  return ["macOS", "Windows", "Linux x64"].flatMap((platform) => {
    const items = installers.filter((installer) => installer.platform === platform);
    return items.length ? [{ platform, items }] : [];
  });
}

const androidPattern = /^OpenArc-Android-.*-arm64\.apk$/i;

/** The newest stable APK. The name alone tells it: the API has listed APKs under another platform. */
export function androidDownload(releases: Release[]) {
  for (const release of releases) {
    if (release.channel !== "stable") continue;
    const asset = release.assets?.find(({ name }) => androidPattern.test(name));
    if (asset) return { label: "arm64 APK", url: asset.downloadURL, size: asset.size };
  }
  return null;
}

/** The releases a build puts into its pages for `bundledDownloads`: the last three stable ones for computers and the
 * one with the newest APK, each with only the files the site offers. */
export function releasesToBundle(releases: Release[]): Release[] {
  const stable = releases.filter((release) => release.channel === "stable" && !isAndroidOnly(release)).slice(0, 3);
  const apk = androidDownload(releases)?.url;
  return releases.flatMap((release) => {
    const assets = (release.assets ?? []).filter(
      ({ name, edition, downloadURL }) =>
        downloadURL === apk ||
        (stable.includes(release) &&
          (/\.(exe|AppImage|deb|rpm)$/i.test(name) || (edition && edition !== "cef" && /\.dmg$/i.test(name)))),
    );
    return stable.includes(release) || assets.length ? [{ ...release, notes: "", assets }] : [];
  });
}

/// iPhone and iPad visitors get the App Store as the main action. iPadOS asks for
/// desktop sites and reports a Mac, which only a touch screen tells apart.
export function appStoreDevice(nav: Pick<Navigator, "userAgent" | "maxTouchPoints">): "iPhone" | "iPad" | null {
  if (/iPhone|iPod/.test(nav.userAgent)) return "iPhone";
  if (/iPad/.test(nav.userAgent) || (/Macintosh/.test(nav.userAgent) && nav.maxTouchPoints > 1)) return "iPad";
  return null;
}

/** Android tablets ask for desktop sites and report a Linux PC, which only the finger as the main pointer tells apart. */
export function isAndroid(agent: string, touchFirst: boolean) {
  return /Android/.test(agent) || (touchFirst && /X11; Linux x86_64/.test(agent));
}

/** Whether a finger is the main pointer here. */
export function isTouchFirst() {
  return window.matchMedia?.("(pointer: coarse)").matches === true;
}

type Device = Pick<Navigator, "userAgent"> & {
  userAgentData?: { getHighEntropyValues(keys: string[]): Promise<{ architecture?: string }> };
};

// Chromium can advertise Win64/x64 on an Arm PC. Only request the CPU family,
// on platforms where it changes the installer, and keep the hint on device.
export async function deviceArchitecture(nav: Device, gpuFormats = textureFormats): Promise<string> {
  if (!/Windows|Linux|Macintosh/.test(nav.userAgent) || /Android/.test(nav.userAgent)) return "";
  let architecture = "";
  try {
    const hints = await nav.userAgentData?.getHighEntropyValues(["architecture"]);
    architecture = hints?.architecture?.toLowerCase() ?? "";
  } catch {
    // The user agent alone decides.
  }
  if (architecture || !/Macintosh/.test(nav.userAgent)) return architecture;
  // Safari and Firefox call every Mac an Intel one. Only Apple's own GPUs take the ETC and ASTC texture formats; a
  // browser that lists neither may still run on one.
  return gpuFormats().some((format) => /_(etc|astc)$/.test(format)) ? "arm" : "";
}

/** The WebGL extensions, empty without WebGL. */
function textureFormats(): string[] {
  const context = document.createElement("canvas").getContext("webgl");
  const extensions = context?.getSupportedExtensions() ?? [];
  context?.getExtension("WEBGL_lose_context")?.loseContext();
  return extensions;
}

export function primaryDownload(
  releases: Release[], agent: string, architecture = "", maxTouchPoints = 0, touchFirst = false, edition: Edition = "chrome",
) {
  const mobile = appStoreDevice({ userAgent: agent, maxTouchPoints });
  if (mobile) return { label: mobile, url: appStoreUrl };
  if (isAndroid(agent, touchFirst)) {
    const apk = androidDownload(releases);
    return apk ? { label: "Android", url: apk.url } : { label: "", url: downloadPageUrl };
  }
  const choices = desktopDownloads(releases, edition);
  const arm = /^(arm|arm64|aarch64)$/i.test(architecture) || /ARM64|aarch64/i.test(agent);
  const preferred = /Windows/.test(agent)
    ? (arm ? "ARM64" : "x64")
    : !arm && /Linux/.test(agent) && (/x86_64|amd64/i.test(agent) || architecture === "x86")
      ? "AppImage" : undefined;
  const installer = choices.find(({ label }) => label === preferred);
  if (installer) return {
    label: installer.platform === "Windows" ? `Windows ${installer.label}` : "Linux AppImage",
    url: installer.url,
  };
  if (/Windows|Linux|CrOS/.test(agent)) {
    return { label: "", url: downloadPageUrl };
  }
  if (architecture === "x86") {
    const intel = latestMacDownload(releases, "Intel", edition);
    return { label: intel === latestMacDownload(releases, "Universal", edition) ? "macOS" : "Intel Mac", url: intel };
  }
  return { label: "macOS", url: latestMacDownload(releases, arm ? "Apple silicon" : "Universal", edition) };
}
