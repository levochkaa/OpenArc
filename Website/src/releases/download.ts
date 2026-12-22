import { type Release, type ReleaseAsset, versionOf } from "./render";

export const appStoreUrl = "https://apps.apple.com/app/openarc/id6832347016";

/** Not `/downloads/`: the site proxies that path to the API, which serves release files there. */
export const downloadPageUrl = "/download/";

const ancillaryAssetNamePattern = /(^|[.\-_\s])(blockmap|checksum|checksums|debug|dsym|manifest|metadata|sha256|sha512|signature|symbols?)([.\-_\s]|$)/i;

// A newer stable release may contain only Windows or Linux installers.
function latestMacInstaller(releases: Release[]) {
  for (const release of releases) {
    if (release.channel !== "stable") continue;
    const asset = getPrimaryMacOSAsset(release.assets ?? []);
    if (asset) return { release, asset };
  }
}

export function latestMacDownload(releases: Release[]) {
  return latestMacInstaller(releases)?.asset.downloadURL ?? "https://github.com/levochkaa/OpenArc/releases/latest";
}

function getPrimaryMacOSAsset(assets: ReleaseAsset[]) {
  let primaryAsset: ReleaseAsset | undefined;
  let primaryAssetScore = 0;

  assets.forEach((asset) => {
    const score = macOSAssetScore(asset);
    if (score > primaryAssetScore) {
      primaryAsset = asset;
      primaryAssetScore = score;
    }
  });

  return primaryAsset;
}

function macOSAssetScore(asset: ReleaseAsset) {
  const assetName = asset.name.toLowerCase();
  const contentType = asset.contentType.toLowerCase();

  if (
    (asset.platform && asset.platform !== "macos") ||
    (asset.edition && asset.edition !== "chrome") ||
    /^openarc-(windows|linux|webkit|full|ladybird|cef)-/.test(assetName) ||
    ancillaryAssetNamePattern.test(assetName)
  ) {
    return 0;
  }

  // Only the default Chromium edition is offered on the website.
  if (assetName.endsWith(".dmg") || contentType === "application/x-apple-diskimage") {
    return asset.edition === "chrome" ? 42 : 40;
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

export function desktopDownloads(releases: Release[]) {
  const stable = releases
    .filter((release) => release.channel === "stable")
    .flatMap((release) => (release.assets ?? []).map((asset) => ({ release, asset })));
  return packages.flatMap(([platform, label, pattern]) => {
    const found = stable.find(({ asset }) => pattern.test(asset.name));
    return found
      ? [{ platform, label, url: found.asset.downloadURL, size: found.asset.size, version: versionOf(found.release).version }]
      : [];
  });
}

/** The newest stable installers by platform, for the download page; a platform without one is left out. */
export function downloadGroups(releases: Release[]) {
  const mac = latestMacInstaller(releases);
  const installers = [
    ...(mac
      ? [{
          platform: "macOS",
          label: "Apple silicon & Intel",
          url: mac.asset.downloadURL,
          size: mac.asset.size,
          version: versionOf(mac.release).version,
        }]
      : []),
    ...desktopDownloads(releases),
  ];
  return ["macOS", "Windows", "Linux x64"].flatMap((platform) => {
    const items = installers.filter((installer) => installer.platform === platform);
    return items.length ? [{ platform, version: items[0].version, items }] : [];
  });
}

/// iPhone and iPad visitors get the App Store as the main action. iPadOS asks for
/// desktop sites and reports a Mac, which only a touch screen tells apart.
export function appStoreDevice(nav: Pick<Navigator, "userAgent" | "maxTouchPoints">): "iPhone" | "iPad" | null {
  if (/iPhone|iPod/.test(nav.userAgent)) return "iPhone";
  if (/iPad/.test(nav.userAgent) || (/Macintosh/.test(nav.userAgent) && nav.maxTouchPoints > 1)) return "iPad";
  return null;
}

type Device = Pick<Navigator, "userAgent"> & {
  userAgentData?: { getHighEntropyValues(keys: string[]): Promise<{ architecture?: string }> };
};

// Chromium can advertise Win64/x64 on an Arm PC. Only request the CPU family,
// on platforms where it changes the installer, and keep the hint on device.
export async function deviceArchitecture(nav: Device): Promise<string> {
  if (!/Windows|Linux/.test(nav.userAgent) || /Android/.test(nav.userAgent)) return "";
  try {
    const hints = await nav.userAgentData?.getHighEntropyValues(["architecture"]);
    return hints?.architecture?.toLowerCase() ?? "";
  } catch {
    return "";
  }
}

export function primaryDownload(releases: Release[], agent: string, architecture = "", maxTouchPoints = 0) {
  const mobile = appStoreDevice({ userAgent: agent, maxTouchPoints });
  if (mobile) return { label: mobile, url: appStoreUrl };
  const choices = desktopDownloads(releases);
  const arm = /^(arm|arm64|aarch64)$/i.test(architecture) || /ARM64|aarch64/i.test(agent);
  const preferred = /Windows/.test(agent)
    ? (arm ? "ARM64" : "x64")
    : !arm && /Linux/.test(agent) && !/Android/.test(agent) && (/x86_64|amd64/i.test(agent) || architecture === "x86")
      ? "AppImage" : undefined;
  const installer = choices.find(({ label }) => label === preferred);
  if (installer) return {
    label: installer.platform === "Windows" ? `Windows ${installer.label}` : "Linux AppImage",
    url: installer.url,
  };
  if (/Windows|Android|Linux|CrOS/.test(agent)) {
    return { label: "", url: downloadPageUrl };
  }
  return { label: "macOS", url: latestMacDownload(releases) };
}
