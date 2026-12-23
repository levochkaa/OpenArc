import { useEffect, useMemo, useState } from "react";
import { bundledDownloads, deviceArchitecture, isTouchFirst, primaryDownload } from "./download";
import type { Release, ReleasesResponse } from "./render";
import { releaseUrl } from "./url";

const releasesApiUrl = import.meta.env.VITE_RELEASES_API_URL ?? "https://api.openarcbrowser.app/v1/releases";

/** The releases from the API, the stable ones among them, and what to download on this device. `downloads` ends with the
 * installers built into the page, for when the API has not answered, failed, or left an older installer out. */
export function useReleases() {
  const [releases, setReleases] = useState<Release[]>([]);
  const [status, setStatus] = useState<"loading" | "loaded" | "failed">("loading");
  const [architecture, setArchitecture] = useState("");

  useEffect(() => {
    const controller = new AbortController();

    fetch(releaseUrl(releasesApiUrl), { signal: controller.signal })
      .then((response) => {
        if (!response.ok) {
          throw new Error(`Release lookup failed with ${response.status}`);
        }

        return response.json() as Promise<ReleasesResponse>;
      })
      .then((payload) => {
        setReleases(payload.releases);
        setStatus("loaded");
      })
      .catch(() => {
        if (!controller.signal.aborted) setStatus("failed");
      });

    return () => {
      controller.abort();
    };
  }, []);

  useEffect(() => {
    void deviceArchitecture(navigator).then(setArchitecture);
  }, []);

  // Betas are for people who opt in from the app: the site lists stable releases only. The helpers that read `downloads`
  // skip betas too, except for Android, which has nothing else.
  const stableReleases = useMemo(() => releases.filter((release) => release.channel === "stable"), [releases]);
  const bundled = useMemo(bundledDownloads, []);
  const downloads = useMemo(() => [...releases, ...bundled], [releases, bundled]);
  const primary = primaryDownload(
    downloads, navigator.userAgent, architecture, navigator.maxTouchPoints, isTouchFirst(),
  );

  return { releases, stableReleases, downloads, primary, status };
}
