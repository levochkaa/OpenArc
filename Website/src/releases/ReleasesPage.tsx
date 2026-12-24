import { LanguageList } from "../i18n/LanguageMenu";
import { rich, useSite } from "../i18n/site";
import { sourceUrl, Topbar } from "../Topbar";
import { latestMacDownload } from "./download";
import { type Release, renderReleases } from "./render";
import type { TranslatedNotes } from "./translation";

/** The release notes page as the build writes it; `main.ts` then keeps its list and download link fresh. */
export function ReleasesPage({ releases, notes }: { releases: Release[]; notes: TranslatedNotes }) {
  const site = useSite();
  const { t, href } = site;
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
      <main className="timeline" aria-label={t("Releases")}>
        <div id="release-list" dangerouslySetInnerHTML={{ __html: renderReleases(releases, site, notes) }} />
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
