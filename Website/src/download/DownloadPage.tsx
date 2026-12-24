import { LanguageList } from "../i18n/LanguageMenu";
import { formatSize, rich, type Translate, useSite } from "../i18n/site";
import { androidDownload, appStoreUrl, downloadGroups } from "../releases/download";
import { releaseUrl } from "../releases/url";
import { useReleases } from "../releases/useReleases";
import { sourceUrl, Topbar } from "../Topbar";
import { PackageManagers } from "./PackageManagers";

/** Every installer on one screen, for people the main download button guessed wrong. */
export function DownloadPage() {
  const { language, t, href } = useSite();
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
        <h1>{t("All downloads.")}</h1>
        <p className="download-lead">{t("Pick the one that fits your device.")}</p>
        {groups.length === 0 && (
          <p className="download-status" role="status">
            {status === "loading"
              ? t("Loading the Mac, Windows, Linux and Android downloads…")
              : rich(
                  t(`The Mac, Windows and Linux downloads didn’t load. They’re also on <latest>GitHub</latest>, and the
                    Android beta is under <all>all releases</all> there.`),
                  {
                    latest: (inner) => <a href={`${sourceUrl}/releases/latest`}>{inner}</a>,
                    all: (inner) => <a href={`${sourceUrl}/releases`}>{inner}</a>,
                  },
                )}
          </p>
        )}
        {apk?.url === primary.url && android}
        <div className="download-tickets">
          {groups.map(({ platform, items }) => (
            <Ticket
              key={platform}
              title={platform}
              items={items.map(({ label, url, size }) => ({
                label: installerLabel(t, label),
                url,
                note: formatSize(language, size),
              }))}
              primaryUrl={primary.url}
            />
          ))}
          <Ticket
            title={t("iPhone & iPad")}
            items={[{ label: t("Open App Store"), url: appStoreUrl }]}
            primaryUrl={primary.url}
          />
        </div>
        {apk?.url !== primary.url && android}
        <PackageManagers />
      </main>
      <footer>
        <a href={href("/")}>{t("Home")}</a>
        <a href={href("/releases/")}>{t("Release notes")}</a>
        <a href={href("/privacy/")}>{t("Privacy policy")}</a>
        <a href={href("/terms/")}>{t("Terms")}</a>
      </footer>
      <LanguageList />
    </div>
  );
}

/** The processor names among the labels of `downloadGroups`; file formats stay as they are. */
function installerLabel(t: Translate, label: string): string {
  if (label === "Apple silicon") return t("Apple silicon");
  if (label === "Apple silicon & Intel") return t("Apple silicon & Intel");
  return label === "Universal" ? t("Universal") : label;
}

type TicketProps = {
  title: string;
  items: { label: string; url: string; note?: string }[];
  primaryUrl: string;
};

/** The hero's App Store ticket, torn between the platform and its installers. */
function Ticket({ title, items, primaryUrl }: TicketProps) {
  const { t } = useSite();
  const matches = items.some(({ url }) => url === primaryUrl);
  return (
    <section className="download-ticket" aria-label={title}>
      <div className="download-stub">
        <div className="download-name">
          <h2>{title}</h2>
          {matches && <span className="download-mark">{t("This device")}</span>}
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

/** The one ticket with a single file, wide under the others. */
function AndroidTicket({ apk, isPrimary }: { apk: NonNullable<ReturnType<typeof androidDownload>>; isPrimary: boolean }) {
  const { language, t } = useSite();
  const size = formatSize(language, apk.size);
  return (
    <section className="download-ticket download-android" aria-label="Android">
      <div className="download-stub">
        <div className="download-name">
          <h2>Android</h2>
          {apk.isBeta && <span className="download-mark">{t("Beta")}</span>}
        </div>
      </div>
      <div className="download-android-body">
        <a className={isPrimary ? "is-primary" : undefined} href={releaseUrl(apk.url)}>
          <span>{apk.label}</span>
          {size && <small>{size}</small>}
        </a>
      </div>
    </section>
  );
}
