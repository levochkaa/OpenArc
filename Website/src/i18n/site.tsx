import { createContext, type ReactNode, useContext, useSyncExternalStore } from "react";
import { direction, type Language, localPath } from "./languages";

/** Gives a text in the page's language. The English text, written out in the call, is its key in `strings/*.json`:
 * `build/catalog.ts` reads the calls from the source. `{name}` takes a value. */
export type Translate = (english: string, values?: Record<string, string>) => string;

export type Site = {
  language: Language;
  /** The page's address in English, such as `/download/`. */
  path: string;
  t: Translate;
};

/** A text may span lines in the source; its key has single spaces. */
export function textKey(english: string): string {
  return english.replace(/\s+/g, " ").trim();
}

export function createSite(language: Language, path: string, strings: Record<string, string>): Site {
  return {
    language,
    path,
    t: (english, values = {}) => {
      const key = textKey(english);
      let text = strings[key] ?? key;
      // A left-to-right mark, or the shortcut reads T⌘ between right-to-left words.
      if (direction(language) === "rtl") text = text.replace(/⌘/g, "\u200e⌘");
      return text.replace(/\{(\w+)\}/g, (place, name: string) => values[name] ?? place);
    },
  };
}

/** The language, path and strings the build wrote into this page. */
export function siteFromDocument(): Site {
  const strings = document.getElementById("strings")?.textContent;
  const { language = "en", path = "/" } = document.documentElement.dataset;
  return createSite(language as Language, path, strings ? JSON.parse(strings) : {});
}

const SiteContext = createContext(createSite("en", "/", {}));
export const SiteProvider = SiteContext.Provider;

export function useSite() {
  const site = useContext(SiteContext);
  return { ...site, href: (path: string) => localPath(site.language, path) };
}

/** Fills `<name>…</name>` in a text, so that a translation can move a link or a bold word. */
export function rich(text: string, marks: Record<string, (inner: string) => ReactNode>): ReactNode[] {
  const parts: ReactNode[] = [];
  let last = 0;
  for (const match of text.matchAll(/<(\w+)>(.*?)<\/\1>/g)) {
    parts.push(text.slice(last, match.index), <Part key={match.index}>{marks[match[1]](match[2])}</Part>);
    last = match.index + match[0].length;
  }
  return [...parts, text.slice(last)];
}

function Part({ children }: { children: ReactNode }) {
  return children;
}

export const bold = { b: (inner: string) => <strong>{inner}</strong> };

const subscribe = () => () => {};

/** False in the HTML the build writes and while React takes it over; what depends on the device waits for true. */
export function useInBrowser(): boolean {
  return useSyncExternalStore(subscribe, () => true, () => false);
}

/** Digits stay Western in every language, as in the texts. */
export function formatDate(language: Language, value: string | null, month: "short" | "long"): string | null {
  const date = new Date(value ?? "");
  if (Number.isNaN(date.getTime())) return null;
  return new Intl.DateTimeFormat(language, {
    month,
    day: "numeric",
    year: "numeric",
    timeZone: "UTC",
    numberingSystem: "latn",
  }).format(date);
}

export function formatSize(language: Language, bytes: number | null): string | undefined {
  if (!bytes) return undefined;
  return new Intl.NumberFormat(language, {
    style: "unit",
    unit: "megabyte",
    maximumFractionDigits: 0,
    numberingSystem: "latn",
  }).format(bytes / 1_000_000);
}
