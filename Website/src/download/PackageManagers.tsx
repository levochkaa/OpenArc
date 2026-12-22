import { useState } from "react";

/** Commands match docs/releasing.md, "Package managers", which says how each one is published. */
export const packageManagers = [
  { name: "Homebrew", command: "brew install levochkaa/tap/openarc" },
  { name: "Arch & Omarchy", command: "curl -fLO https://openarcbrowser.app/PKGBUILD && makepkg -si" },
  { name: "Flatpak", command: "flatpak install https://api.openarcbrowser.app/linux/flatpak/openarc.flatpakref" },
  { name: "Nix", command: "nix run github:levochkaa/OpenArc" },
];

/** One command at a time, so the page stays on one screen. */
export function PackageManagers() {
  const [shown, setShown] = useState(() =>
    /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent) ? 1 : 0,
  );
  const [result, setResult] = useState("");
  const { command } = packageManagers[shown];

  async function copy() {
    try {
      await navigator.clipboard.writeText(command);
      setResult("Copied");
    } catch {
      setResult("Select and copy");
    }
  }

  return (
    <section className="packages" aria-labelledby="packages-title">
      <h2 id="packages-title">Or install from a terminal</h2>
      <div className="packages-names" role="group" aria-label="Package manager">
        {packageManagers.map((manager, index) => (
          <button
            aria-pressed={index === shown}
            key={manager.name}
            type="button"
            onClick={() => {
              setShown(index);
              setResult("");
            }}
          >
            {manager.name}
          </button>
        ))}
      </div>
      <div className="packages-command">
        <code>{command}</code>
        <button type="button" onClick={copy}>
          <span aria-live="polite">{result || "Copy"}</span>
        </button>
      </div>
    </section>
  );
}
