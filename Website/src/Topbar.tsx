import { LanguageButton } from "./i18n/LanguageMenu";
import { useSite } from "./i18n/site";
import { appStoreUrl } from "./releases/download";

export const sourceUrl = "https://github.com/levochkaa/OpenArc";
export { appStoreUrl };

export function Topbar({ downloadUrl, onReleases = false }: { downloadUrl: string; onReleases?: boolean }) {
  const { t, href } = useSite();
  return (
    <nav className="topbar" aria-label={t("Primary")}>
      <a className="logo" href={href("/")} aria-label={t("OpenArc home")}>
        <LogoMark />
      </a>
      <LanguageButton />
      <div className="topbar-links">
        <a href={href("/releases/")} aria-current={onReleases ? "page" : undefined}>
          {t("Releases")}
        </a>
        <a href={sourceUrl}>{t("Source")}</a>
        <a href={appStoreUrl}>App Store</a>
        <a href={downloadUrl} data-download>
          {t("Download")}
        </a>
      </div>
    </nav>
  );
}

/** The arch over a shorter leg from the app icon, in one color. */
export function LogoMark() {
  return (
    <svg className="logo-mark" viewBox="33 26 948 541" aria-hidden="true">
      <path d="M 195,300 C 220.8,257.4 278.9,225.0 330,225 C 359.5,225.0 453.0,257.2 453,282 C 453.0,288.1 431.4,300.8 424,313 L 273.76,557.63 Q 268,567 257.00,567.00 L 44.00,567.00 Q 33,567 38.71,557.60 Z" />
      <path d="M 584,300 C 537.8,223.9 447.6,165.0 360,165 C 325.2,165.0 305.2,170.0 273,178 C 313.0,89.1 408.1,26.0 508,26 C 615.1,26.0 684.6,80.1 738,168 L 975.28,557.61 Q 981,567 970.00,567.00 L 757.00,567.00 Q 746,567 740.29,557.60 Z" />
    </svg>
  );
}
