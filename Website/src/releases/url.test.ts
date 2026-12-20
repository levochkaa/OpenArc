import { expect, it } from "vitest";
import { releaseUrl } from "./url";

it("keeps release requests and installers on the mirror", () => {
  for (const path of ["/v1/releases", "/v1/releases?limit=100", "/v1/releases/assets/123/app.dmg", "/downloads/app.dmg"]) {
    const url = "https://api.openarcbrowser.app" + path;
    expect(releaseUrl(url, "ru.openarc.su")).toBe(path);
    expect(releaseUrl(url, "openarcbrowser.app")).toBe(url);
  }
});

it("leaves other endpoints and external links alone", () => {
  for (const url of ["https://api.openarcbrowser.app/v1/auth", "https://github.com/levochkaa/OpenArc/releases/latest", "/v1/releases"]) {
    expect(releaseUrl(url, "ru.openarc.su")).toBe(url);
  }
});
