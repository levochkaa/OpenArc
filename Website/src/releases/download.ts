import type { Release, ReleaseAsset } from "./render";

const ancillaryAssetNamePattern = /(^|[.\-_\s])(blockmap|checksum|checksums|debug|dsym|manifest|metadata|sha256|sha512|signature|symbols?)([.\-_\s]|$)/i;

// A newer stable release may contain only Windows or Linux installers.
export function latestMacDownload(releases: Release[]) {
  for (const release of releases) {
    if (release.channel !== "stable") continue;
    const asset = getPrimaryMacOSAsset(release.assets ?? []);
    if (asset) return asset.downloadURL;
  }
  return "https://github.com/levochkaa/OpenArc/releases/latest";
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
    /^openarc-(windows|linux)-/.test(assetName) ||
    ancillaryAssetNamePattern.test(assetName)
  ) {
    return 0;
  }

  // A release carries several editions; the page offers chrome, the default one, and in a release from before it
  // existed, cef, which was.
  if (assetName.endsWith(".dmg") || contentType === "application/x-apple-diskimage") {
    return asset.edition === "chrome" ? 42 : asset.edition === "cef" ? 41 : 40;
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

const packages = [
  ["Windows x64", /-x64-setup\.exe$/i],
  ["Windows ARM64", /-arm64-setup\.exe$/i],
  ["Linux AppImage", /-x86_64\.AppImage$/i],
  ["Debian / Ubuntu", /_amd64\.deb$/i],
  ["Fedora", /\.x86_64\.rpm$/i],
] as const;

export function desktopDownloads(releases: Release[]) {
  const stable = releases.filter((release) => release.channel === "stable").flatMap((release) => release.assets ?? []);
  return packages.flatMap(([label, pattern]) => {
    const asset = stable.find(({ name }) => pattern.test(name));
    return asset ? [{ label, url: asset.downloadURL }] : [];
  });
}

export function primaryDownload(releases: Release[], agent: string) {
  const choices = desktopDownloads(releases);
  const preferred = /Windows/.test(agent)
    ? (/ARM64|aarch64/i.test(agent) ? "Windows ARM64" : "Windows x64")
    : /Linux x86_64/.test(agent) && !/Android/.test(agent) ? "Linux AppImage" : undefined;
  return choices.find(({ label }) => label === preferred) ?? { label: "macOS", url: latestMacDownload(releases) };
}
