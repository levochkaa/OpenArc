// The mirror exposes the public release feed and downloads on its own host.
export function releaseUrl(url: string, hostname = window.location.hostname): string {
  if (hostname !== "ru.openarc.su") return url;
  return url.replace(/^https:\/\/api\.openarc\.su\/(?=v1\/releases(?:[/?]|$)|downloads\/)/, "/");
}
