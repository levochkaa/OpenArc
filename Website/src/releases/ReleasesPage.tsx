import { LanguageList } from "../i18n/LanguageMenu";
import { rich, useSite } from "../i18n/site";
import { sourceUrl, Topbar } from "../Topbar";
import { latestMacDownload } from "./download";
import { type Platform, platforms, type Release, renderReleases, renderStoreReleases, type StoreRelease, systems } from "./render";
import type { TranslatedNotes } from "./translation";

/** The release notes page as the build writes it; `main.ts` then keeps its list and download link fresh. */
export function ReleasesPage({ releases, store, notes }: { releases: Release[]; store: StoreRelease[]; notes: TranslatedNotes }) {
  const site = useSite();
  const { t, href } = site;
  const names: Record<Platform, string> = { desktop: t("Desktop"), ios: "iOS", android: "Android" };
  const list = (platform: Platform) =>
    platform === "ios" ? renderStoreReleases(store, site, notes) : renderReleases(releases, platform, site, notes);
  return (
    <>
      <header className="band">
        <Topbar downloadUrl={latestMacDownload(releases)} onReleases />
        <div className="band-copy">
          <h1>{t("What’s new.")}</h1>
          <p>{t("Every stable OpenArc release, newest first: what changed, and when.")}</p>
        </div>
      </header>
      <div className="teeth" aria-hidden="true">
        <div className="teeth-blue" />
      </div>
      {/* `main.ts` shows one platform at a time; without it all of them stand here and the links lead to each. */}
      <main className="timeline is-pending" aria-label={t("Releases")}>
        <nav className="platforms" aria-label={t("Platform")}>
          {platforms.map((platform) => (
            <a key={platform} href={`#${platform}`}>{names[platform]}</a>
          ))}
        </nav>
        <nav className="platforms systems" aria-label={names.desktop}>
          <a href="#desktop">{t("All")}</a>
          {Object.entries(systems).map(([id, name]) => (
            <a key={id} href={`#${id}`}>{name}</a>
          ))}
        </nav>
        {platforms.map((platform) => (
          <section
            key={platform}
            id={platform}
            className="release-list"
            aria-label={names[platform]}
            dangerouslySetInnerHTML={{ __html: list(platform) }}
          />
        ))}
        <p id="release-status" className="release-status" hidden>
          {rich(t("The release notes didn’t load. They’re also on <github>GitHub</github>."), {
            github: (inner) => <a href={`${sourceUrl}/releases`}>{inner}</a>,
          })}
        </p>
      </main>
      <footer className="site-footer">
        <div className="footer-logo" aria-hidden="true" />
        <div className="footer-links">
          <a href={href("/")}>{t("Home")}</a>
          <a href={href("/privacy/")}>{t("Privacy policy")}</a>
          <a href={href("/terms/")}>{t("Terms")}</a>
          <a href={sourceUrl}>GitHub</a>
        </div>
        <LanguageList />
      </footer>
    </>
  );
}
