// Runs in the head of every page, before anything shows; the build puts the site's languages in place of LANGUAGES.
// An English address opens in the language the visitor chose here, else in the first one of their browser's that the
// site has. An address with a language in it stays as it is.
(() => {
  const languages = LANGUAGES;
  const key = "openarc-language";

  // The same rules as `preferred` in the desktop shell (`ui/settings/strings.rs`).
  function preferred(codes) {
    for (const code of codes) {
      const normalized = code.toLowerCase();
      const [base, ...rest] = normalized.split("-");
      if (base === "zh") {
        const traditional = !rest.includes("hans") && rest.some((part) => ["hant", "tw", "hk", "mo"].includes(part));
        return traditional ? "zh-Hant" : "zh-Hans";
      }
      const exact = languages.find((language) => language.toLowerCase() === normalized);
      if (exact) return exact;
      const alias = { no: "nb", nn: "nb", pt: "pt-BR", iw: "he", in: "id" }[base] ?? base;
      if (languages.includes(alias)) return alias;
    }
    return "en";
  }

  document.addEventListener("click", (event) => {
    const link = event.target.closest?.("a[data-language]");
    if (!link) return;
    link.hash = location.hash;
    try {
      localStorage.setItem(key, link.dataset.language);
    } catch {
      // Without storage the choice lasts until the next English address.
    }
  });

  const root = document.documentElement;
  if (root.dataset.language !== "en") return;
  // From a translated page, a link here asks for the English text.
  const from = document.referrer.startsWith(`${location.origin}/`) ? new URL(document.referrer).pathname.split("/")[1] : "";
  if (languages.includes(from)) return;
  let chosen = null;
  try {
    chosen = localStorage.getItem(key);
  } catch {
    // The browser's languages decide.
  }
  const language = languages.includes(chosen) ? chosen : preferred(navigator.languages ?? [navigator.language]);
  if (language === "en") return;
  root.style.visibility = "hidden";
  location.replace(`/${language}${location.pathname}${location.search}${location.hash}`);
})();
