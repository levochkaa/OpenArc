import { useState } from "react";
import { useInBrowser, useSite } from "../i18n/site";

/** Commands match docs/releasing.md, "Package managers", which says how each one is published. */
export const packageManagers = [
  { name: "Homebrew", command: "brew install levochkaa/tap/openarc" },
  { name: "Arch & Omarchy", command: "curl -fLO https://openarcbrowser.app/PKGBUILD && makepkg -si" },
  { name: "Flatpak", command: "flatpak install https://api.openarcbrowser.app/linux/flatpak/openarc.flatpakref" },
  { name: "Nix", command: "nix run github:levochkaa/OpenArc" },
];

/** One command at a time, so the page stays on one screen. */
export function PackageManagers() {
  const { t } = useSite();
  const onLinux = useInBrowser() && /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent);
  const [chosen, setChosen] = useState<number | null>(null);
  const shown = chosen ?? (onLinux ? 1 : 0);
  const [result, setResult] = useState("");
  const { command } = packageManagers[shown];

  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setResult(t("Copied"));
    } catch {
      setResult(t("Select and copy"));
    }
  }

  return (
    <section className="packages" aria-labelledby="packages-title">
      <h2 id="packages-title">{t("Or install from a terminal")}</h2>
      <div className="packages-names keycaps" role="group" aria-label={t("Package manager")}>
        {packageManagers.map((manager, index) => (
          <button
            aria-pressed={index === shown}
            key={manager.name}
            type="button"
            onClick={() => {
              setChosen(index);
              setResult("");
            }}
          >
            {manager.name}
          </button>
        ))}
      </div>
      <div className="packages-command">
        <code dir="ltr">{command}</code>
        <button type="button" onClick={copy}>
          <span aria-live="polite">{result || t("Copy")}</span>
        </button>
      </div>
    </section>
  );
}
