import { appStoreUrl, downloadGroups } from "../releases/download";
import { releaseUrl } from "../releases/url";
import { useReleases } from "../releases/useReleases";
import { sourceUrl, Topbar } from "../Topbar";
import { PackageManagers } from "./PackageManagers";

/** Every installer on one screen, for people the main download button guessed wrong. */
export function DownloadPage() {
  const { downloads, primary, status } = useReleases();
  const groups = downloadGroups(downloads);

  return (
    <div className="download-page">
      <header>
        <Topbar downloadUrl={releaseUrl(primary.url)} />
      </header>
      <main>
        <h1>All downloads.</h1>
        <p className="download-lead">Pick the one that fits your device.</p>
        {groups.length === 0 && (
          <p className="download-status" role="status">
            {status === "loading" ? (
              "Loading the Mac, Windows and Linux downloads…"
            ) : (
              <>
                The Mac, Windows and Linux downloads didn’t load. They’re also on{" "}
                <a href={`${sourceUrl}/releases/latest`}>GitHub</a>.
              </>
            )}
          </p>
        )}
        <div className="download-tickets">
          {groups.map(({ platform, version, items }) => (
            <Ticket
              key={platform}
              title={platform}
              detail={`Version ${version}`}
              items={items.map((item) => ({ ...item, note: formatSize(item.size) }))}
              primaryUrl={primary.url}
            />
          ))}
          <Ticket
            title="iPhone & iPad"
            detail="On the App Store"
            items={[{ label: "Open App Store", url: appStoreUrl }]}
            primaryUrl={primary.url}
          />
        </div>
        <PackageManagers />
      </main>
      <footer>
        <a href="/">Home</a>
        <a href="/releases/">Release notes</a>
        <a href="/privacy/">Privacy policy</a>
        <a href="/terms/">Terms</a>
      </footer>
    </div>
  );
}

type TicketProps = {
  title: string;
  detail: string;
  items: { label: string; url: string; note?: string }[];
  primaryUrl: string;
};

/** The hero's App Store ticket, torn between the platform and its installers. */
function Ticket({ title, detail, items, primaryUrl }: TicketProps) {
  const matches = items.some(({ url }) => url === primaryUrl);
  return (
    <section className="download-ticket" aria-label={title}>
      <div className="download-stub">
        <h2>{title}</h2>
        <p>{matches ? "Matches this device" : detail}</p>
      </div>
      <ul>
        {items.map(({ label, url, note }) => (
          <li key={label}>
            <a className={url === primaryUrl ? "is-primary" : undefined} href={releaseUrl(url)}>
              <span>{label}</span>
              {note && <small>{note}</small>}
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}

function formatSize(bytes: number | null) {
  return bytes ? `${Math.round(bytes / 1_000_000)} MB` : undefined;
}
