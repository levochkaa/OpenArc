import { androidDownload, appStoreUrl, downloadGroups } from "../releases/download";
import { releaseUrl } from "../releases/url";
import { useReleases } from "../releases/useReleases";
import { sourceUrl, Topbar } from "../Topbar";
import { PackageManagers } from "./PackageManagers";

/** Every installer on one screen, for people the main download button guessed wrong. */
export function DownloadPage() {
  const { downloads, primary, status } = useReleases();
  const groups = downloadGroups(downloads);
  const apk = androidDownload(downloads);
  const android = apk && <AndroidTicket apk={apk} isPrimary={apk.url === primary.url} />;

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
              "Loading the Mac, Windows, Linux and Android downloads…"
            ) : (
              <>
                The Mac, Windows and Linux downloads didn’t load. They’re also on{" "}
                <a href={`${sourceUrl}/releases/latest`}>GitHub</a>, and the Android beta is under{" "}
                <a href={`${sourceUrl}/releases`}>all releases</a> there.
              </>
            )}
          </p>
        )}
        {apk?.url === primary.url && android}
        <div className="download-tickets">
          {groups.map(({ platform, items }) => (
            <Ticket
              key={platform}
              title={platform}
              items={items.map((item) => ({ ...item, note: formatSize(item.size) }))}
              primaryUrl={primary.url}
            />
          ))}
          <Ticket
            title="iPhone & iPad"
            items={[{ label: "Open App Store", url: appStoreUrl }]}
            primaryUrl={primary.url}
          />
        </div>
        {apk?.url !== primary.url && android}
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
  items: { label: string; url: string; note?: string }[];
  primaryUrl: string;
};

/** The hero's App Store ticket, torn between the platform and its installers. */
function Ticket({ title, items, primaryUrl }: TicketProps) {
  const matches = items.some(({ url }) => url === primaryUrl);
  return (
    <section className="download-ticket" aria-label={title}>
      <div className="download-stub">
        <div className="download-name">
          <h2>{title}</h2>
          {matches && <span className="download-mark">This device</span>}
        </div>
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

/** Android has no store to install the app, so its ticket is wide and says how it updates. */
function AndroidTicket({ apk, isPrimary }: { apk: NonNullable<ReturnType<typeof androidDownload>>; isPrimary: boolean }) {
  const size = formatSize(apk.size);
  return (
    <section className="download-ticket download-android" aria-label="Android">
      <div className="download-stub">
        <div className="download-name">
          <h2>Android</h2>
          {apk.isBeta && <span className="download-mark">Beta</span>}
        </div>
      </div>
      <div className="download-android-body">
        <div>
          <a className={isPrimary ? "is-primary" : undefined} href={releaseUrl(apk.url)}>
            <span>{apk.label}</span>
            {size && <small>{size}</small>}
          </a>
          <p>Needs Android 10 or newer</p>
        </div>
        <div>
          <p>New versions show up in the app. You can also check in Settings.</p>
        </div>
      </div>
    </section>
  );
}

function formatSize(bytes: number | null) {
  return bytes ? `${Math.round(bytes / 1_000_000)} MB` : undefined;
}
