import { languageNames, languages, localPath } from "./languages";
import { useSite } from "./site";

const listId = "languages";

/** Opens the page's `LanguageList`; the browser does it, without a script. */
export function LanguageButton() {
  const { language, t } = useSite();
  const name = languageNames[language];
  return (
    <button
      aria-label={t("Language: {language}", { language: name })}
      className="language-button"
      popoverTarget={listId}
      type="button"
    >
      <svg aria-hidden="true" viewBox="0 0 20 20">
        <circle cx="10" cy="10" r="8" />
        <ellipse cx="10" cy="10" rx="3.6" ry="8" />
        <path d="M2 10h16" />
      </svg>
      <span>{name}</span>
    </button>
  );
}

/** This page in every language. Goes at the end of the page: a browser without popovers shows it there as a list. */
export function LanguageList() {
  const { language, path, t } = useSite();
  return (
    <nav aria-label={t("Language")} className="language-list" id={listId} popover="auto">
      <ul>
        {languages.map((code) => (
          <li key={code}>
            <a
              aria-current={code === language ? "true" : undefined}
              data-language={code}
              href={localPath(code, path)}
              hrefLang={code}
              lang={code}
            >
              <bdi>{languageNames[code]}</bdi>
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
