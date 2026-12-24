import type { ReactNode } from "react";
import { LanguageButton, LanguageList } from "../i18n/LanguageMenu";
import { formatDate, rich, useSite } from "../i18n/site";
import { sourceUrl } from "../Topbar";

export const email = "<mail>support@openarcbrowser.app</mail>";

/** The links inside the texts of these pages. */
export function useMarks() {
  const { href } = useSite();
  const page = (path: string) => (inner: string) => <a href={href(path)}>{inner}</a>;
  return {
    mail: (inner: string) => <a href={`mailto:${inner}`}>{inner}</a>,
    google: (inner: string) => (
      <a href="https://developers.google.com/terms/api-services-user-data-policy">{inner}</a>
    ),
    download: page("/download/"),
    privacy: page("/privacy/"),
    terms: page("/terms/"),
  };
}

type TextPageProps = {
  title: string;
  /** The day the text took effect. Such a text binds in English, which its translations say. */
  effective?: string;
  children: ReactNode;
};

export function TextPage({ title, effective, children }: TextPageProps) {
  const { language, path, t, href } = useSite();
  return (
    <>
      <header>
        <a href={sourceUrl}>OpenArc</a>
        <LanguageButton />
      </header>
      <main>
        <h1>{title}</h1>
        {effective && (
          <p className="muted">{t("Effective {date}", { date: formatDate(language, effective, "long") ?? "" })}</p>
        )}
        {effective && !language.startsWith("en") && (
          <p className="notice">
            {rich(
              t("This is a translation. If it differs from the <english>English text</english>, the English text applies."),
              {
                english: (inner) => (
                  <a href={path} hrefLang="en">
                    {inner}
                  </a>
                ),
              },
            )}
          </p>
        )}
        {children}
      </main>
      <footer>
        {path === "/terms/" ? (
          <a href={href("/privacy/")}>{t("Privacy Policy")}</a>
        ) : (
          <>
            <a href={href("/terms/")}>{t("Terms of Use")}</a> ·{" "}
            {t(`OpenArc is an independent project, not affiliated with The Browser Company of New York, Inc.`)}
          </>
        )}
      </footer>
      <LanguageList />
    </>
  );
}
