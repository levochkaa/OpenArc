/** The site's languages: the apps' own, under the names their App Language setting shows and in its order.
 * `build/catalog.ts` compares them with the apps' `.lproj` folders. */
export const languageNames = {
  ms: "Bahasa Melayu",
  ca: "Català",
  da: "Dansk",
  de: "Deutsch",
  en: "English",
  "en-AU": "English (Australia)",
  "en-CA": "English (Canada)",
  "en-GB": "English (United Kingdom)",
  es: "Español",
  "es-MX": "Español (México)",
  fr: "Français",
  "fr-CA": "Français (Canada)",
  hr: "Hrvatski",
  id: "Indonesia",
  it: "Italiano",
  hu: "Magyar",
  nl: "Nederlands",
  nb: "Norsk Bokmål",
  pl: "Polski",
  "pt-BR": "Português (Brasil)",
  "pt-PT": "Português (Portugal)",
  ro: "Română",
  sk: "Slovenčina",
  sl: "Slovenščina",
  fi: "Suomi",
  sv: "Svenska",
  vi: "Tiếng Việt",
  tr: "Türkçe",
  cs: "Čeština",
  el: "Ελληνικά",
  ru: "Русский",
  uk: "Українська",
  he: "עברית",
  ur: "اردو",
  ar: "العربية",
  mr: "मराठी",
  hi: "हिन्दी",
  bn: "বাংলা",
  pa: "ਪੰਜਾਬੀ",
  gu: "ગુજરાતી",
  or: "ଓଡ଼ିଆ",
  ta: "தமிழ்",
  te: "తెలుగు",
  kn: "ಕನ್ನಡ",
  ml: "മലയാളം",
  th: "ไทย",
  ja: "日本語",
  "zh-Hans": "简体中文",
  "zh-Hant": "繁體中文",
  ko: "한국어",
} as const;

export type Language = keyof typeof languageNames;

export const languages = Object.keys(languageNames) as Language[];

export function direction(language: Language): "ltr" | "rtl" {
  return language === "ar" || language === "he" || language === "ur" ? "rtl" : "ltr";
}

/** English keeps the addresses the apps, the App Store and GitHub link to; every other language has a folder. */
export function localPath(language: Language, path: string): string {
  return language === "en" ? path : `/${language}${path}`;
}
