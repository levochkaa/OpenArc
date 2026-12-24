// The mirror exposes the public release feed and downloads on its own host.
export function releaseUrl(url: string, hostname = globalThis.location?.hostname): string {
  if (hostname !== "ru.openarc.su") return url;
  return url.replace(/^https:\/\/api\.(?:openarcbrowser\.app|openarc\.su)\/(?=v1\/releases(?:[/?]|$)|downloads\/)/, "/");
}
