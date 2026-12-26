import { useState } from "react";
import { useSite } from "../i18n/site";
import { type Edition, editions } from "../releases/download";

type EditionChoiceProps = { edition: Edition; onChoose: (edition: Edition) => void };

/** The computers' installers with other engines, one line until someone asks for them. Names are those of the app's
 * Settings ▸ General ▸ Edition. */
export function EditionChoice({ edition, onChoose }: EditionChoiceProps) {
  const { t } = useSite();
  const [isOpen, setOpen] = useState(false);
  const names: Record<Edition, string> = { chrome: "Chrome", ladybird: "Ladybird", webkit: "WebKit", full: t("Full") };
  const about: Record<Edition, string> = {
    chrome: t("The Chrome engine. The right choice for almost everyone."),
    ladybird: t("The young Ladybird engine alone. Some sites won’t work yet."),
    webkit: t("Your system’s own web engine. The smallest download."),
    full: t("Chrome and Ladybird in one app. Switch between them in Settings."),
  };

  return (
    <div className="editions">
      <button className="editions-toggle" type="button" aria-expanded={isOpen} onClick={() => setOpen(!isOpen)}>
        {t("Edition")}: {names[edition]}
      </button>
      {isOpen && (
        <>
          <div className="keycaps" role="group" aria-label={t("Edition")}>
            {editions.map((name) => (
              <button aria-pressed={name === edition} key={name} type="button" onClick={() => onChoose(name)}>
                {names[name]}
              </button>
            ))}
          </div>
          <p aria-live="polite">{about[edition]}</p>
        </>
      )}
    </div>
  );
}
