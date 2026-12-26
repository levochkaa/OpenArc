import { releaseUrl } from "./releases/url";
import { useState } from "react";
import { Clip } from "./Clip";
import { type ClipPlatform, isMobile, visitorPlatform, withShortcuts } from "./clipPlatform";
import { LanguageList } from "./i18n/LanguageMenu";
import { bold, formatDate, rich, type Translate, useInBrowser, useSite } from "./i18n/site";
import { appStoreUrl, sourceUrl, Topbar } from "./Topbar";
import { downloadPageUrl, isTouchFirst } from "./releases/download";
import { latestStable, type Release, releaseAnchors } from "./releases/render";
import { translatedLatestNotes } from "./releases/translation";
import { useReleases } from "./releases/useReleases";

export { appStoreDevice } from "./releases/download";

const importItems = (t: Translate) => [
  t("Spaces and pinned tabs"),
  t("Bookmarks"),
  t("Passwords"),
  t("History"),
  t("Sign-ins"),
  t("Extensions"),
];

/** A terminal's text, in English as the command prints it. */
const agentLines = [
  ["$ openarc open github.com/pulls", ""],
  ["$ openarc snapshot -i", ""],
  ["", '- link "Merge queue" [ref=e4]'],
  ["", '- button "Review" [ref=e9]'],
  ["$ openarc click @e9", ""],
  ["$ openarc signin", ""],
  ["", "OpenArc asks you. The agent never sees the password."],
];

const facts = (t: Translate) => [
  [t("Your Arc, imported in a minute."), t("Import")],
  [t("Chrome extensions just work."), t("Extensions")],
  [t("Passkeys with Touch ID or your phone."), t("Passkeys")],
  [t("Every command in one bar."), "⌘T"],
];

const clipPlatforms = (t: Translate): [ClipPlatform, string][] => [
  ["mac", "Mac"],
  ["windows", "Windows"],
  ["linux", "Linux"],
  ["ios", t("iPhone & iPad")],
  ["android", "Android"],
];

const mobileCards = (t: Translate) => [
  {
    name: "cards",
    title: t("Tab cards"),
    text: t("Flick a card up to archive the tab. Undo brings it back."),
    label: t("Swipes move through the tabs shown as cards, and a flick up archives one"),
  },
  {
    name: "reader",
    title: t("Reader Mode"),
    text: t("Leaves only the text of an article."),
    label: t("Reader Mode in the page menu leaves only the text of an article"),
  },
];

const stayCards = (t: Translate) => [
  {
    name: "peek",
    title: t("Peek"),
    text: t("Shift-click a link to open a card. Escape closes it, ⌘O keeps the tab."),
    label: t("A Shift-click on Cascais in a Lisbon travel guide opens its page in a card, which scrolls and closes again"),
  },
  {
    name: "boost",
    title: t("Boosts"),
    text: t("Change a site's colors and fonts, and it stays that way next time."),
    label: t(`The Boost panel gives a Wikipedia article a new font, drags its color from sand through pink to blue,
      turns it dark, then resets it`),
  },
  {
    name: "pip",
    title: t("Picture in Picture"),
    text: t("Leave a playing video and it pops out. Return to put it back."),
    label: t(`Switching to another tab lifts a playing video of an aurora out of the window, and switching back puts it
      in its page`),
  },
];

function App() {
  const { t, href } = useSite();
  const inBrowser = useInBrowser();
  const { releases, primary } = useReleases();
  const latestDownloadUrl = releaseUrl(primary.url);
  const onAndroid = primary.label === "Android";
  const latestRelease = latestStable(releases);
  const [chosen, setChosen] = useState<ClipPlatform | null>(null);
  const platform =
    chosen ?? (inBrowser ? visitorPlatform(navigator.userAgent, navigator.maxTouchPoints, isTouchFirst()) : "mac");
  const mobile = isMobile(platform);

  return (
    <main>
      <section className="hero" aria-labelledby="hero-title">
        <Topbar downloadUrl={latestDownloadUrl} />
        <div className="hero-copy" id="top">
          <a className="ticket" href={onAndroid ? href(downloadPageUrl) : appStoreUrl}>
            <img alt="" height={48} src="/app-icon.png" width={48} />
            <span>
              <strong>{onAndroid ? t("OpenArc for Android is out now!") : t("OpenArc for iPhone and iPad is out now!")}</strong>
              <span>{onAndroid ? t("See how to install it →") : t("Download it on the App Store →")}</span>
            </span>
          </a>
          <h1 id="hero-title">
            <span className="quote-mark quote-open" aria-hidden="true" />
            {t("The browser you loved, still open.")}
            <span className="quote-mark quote-close" aria-hidden="true" />
          </h1>
          <p className="hero-byline">{t("Free · Open source · Mac, Windows, Linux, iOS and Android")}</p>
          <div className={inBrowser ? "hero-actions" : "hero-actions is-pending"} role="group" aria-label={t("Download actions")}>
            <a className="button" href={latestDownloadUrl}>
              {primary.label ? t("Download for {device}", { device: primary.label }) : t("Choose a download")}
            </a>
            {primary.label && (
              <a className="text-action" href={href(downloadPageUrl)}>
                {t("All downloads")}
              </a>
            )}
          </div>
        </div>
        <svg className="stamp" viewBox="0 0 220 120" aria-hidden="true">
          <ellipse cx="110" cy="60" rx="104" ry="52" />
          <text x="110" y="56">{t("OPEN SOURCE")}</text>
          <text x="110" y="76">{t("FREE TO USE")}</text>
        </svg>
        <Clip
          first
          label={
            mobile
              ? t("Two phones and a tablet with OpenArc take turns at the front")
              : t("Three OpenArc windows, one for each Space: Travel, Work and Reading take turns at the front")
          }
          name="hero"
          platform={platform}
        />
        <div
          className={inBrowser ? "clip-platforms" : "clip-platforms is-pending"}
          role="group"
          aria-label={t("Device in the clips")}
        >
          {clipPlatforms(t).map(([id, name]) => (
            <button aria-pressed={id === platform} key={id} type="button" onClick={() => setChosen(id)}>
              {name}
            </button>
          ))}
        </div>
        <a className="more" href="#spaces">
          {t("More details")}
        </a>
      </section>
      <div className="zigzag-top" aria-hidden="true">
        <div className="teeth">
          <div className="teeth-blue" />
        </div>
        <div className="teeth teeth-up">
          <div className="teeth-white" />
        </div>
      </div>

      {mobile ? <MobileFeatures platform={platform} /> : <DesktopFeatures platform={platform} />}

      <section className="feature" aria-labelledby="import-title">
        <h2 id="import-title">{t("Bring your Arc with you.")}</h2>
        <p className="sub">
          {rich(
            t(`The welcome window finds <b>Arc</b>, <b>Chrome</b> and <b>Dia</b> and copies what you pick. Your other
              browser stays exactly as it was.`),
            bold,
          )}
        </p>
        <ul className="checklist">
          {importItems(t).map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      </section>

      <section className="feature" id="agents" aria-labelledby="agents-title">
        <h2 id="agents-title">{t("Lend it to an agent.")}</h2>
        <p className="sub">
          {rich(
            t(`Agents can open, read and click through the <b>openarc</b> command or its MCP server, with your sign-ins.
              Passwords are typed by the browser after you agree, and never reach the agent.`),
            bold,
          )}
        </p>
        <pre className="terminal" aria-label={t("An agent using the openarc command")} dir="ltr" lang="en">
          {agentLines.map(([command, output]) => (
            <span className={command ? "terminal-command" : "terminal-output"} key={command + output}>
              {command || output}
              {"\n"}
            </span>
          ))}
        </pre>
      </section>

      <section className="feature feature-last" aria-labelledby="own-title">
        <h2 id="own-title">{t("The comfort of owning it.")}</h2>
        <p className="sub">
          {t("OpenArc is open source and needs no account. Your tabs, history and passwords stay on your device.")}
        </p>
        <a className="text-link" href={sourceUrl}>
          {t("Read the source →")}
        </a>
      </section>

      <div className="zigzag-cream-top" aria-hidden="true">
        <div className="teeth">
          <div className="teeth-white" />
        </div>
      </div>
      <section className="facts" aria-label={t("What comes with it")}>
        <div className="facts-icons" aria-hidden="true">
          <span>✦</span>
          <span>♥</span>
          <span>☺</span>
        </div>
        <div className="facts-grid">
          {facts(t).map(([text, tag]) => (
            <figure key={tag}>
              <p>{text}</p>
              <figcaption dir="auto">{withShortcuts(platform, tag)}</figcaption>
            </figure>
          ))}
        </div>
      </section>

      {latestRelease && (
        <section className="releases" id="releases" aria-labelledby="releases-title">
          <div className="section-heading">
            <h2 id="releases-title">{t("What’s new.")}</h2>
          </div>
          <ReleaseCard
            release={latestRelease}
            detailsUrl={`${href("/releases/")}#${releaseAnchors(releases).get(latestRelease.id)}`}
          />
          <div className="release-more">
            <a className="text-link" href={href("/releases/")}>
              {t("All releases →")}
            </a>
          </div>
        </section>
      )}

      <footer className="site-footer">
        <div className="zigzag-blue-top" aria-hidden="true">
          <div className="teeth">
            <div className="teeth-white" />
          </div>
        </div>
        <section className="download" aria-labelledby="download-title">
          <h2 id="download-title">
            {rich(t("Make yourself at <em>home</em> again."), { em: (inner) => <em>{inner}</em> })}
          </h2>
          <div className="download-actions">
            {primary.label && (
              <a className="button" href={latestDownloadUrl}>
                {t("Download latest")}
              </a>
            )}
            <a className="text-action" href={href(downloadPageUrl)}>
              {t("All downloads")}
            </a>
          </div>
        </section>
        <div className="footer-row">
          <div className="footer-logo" aria-hidden="true" />
          <div className="footer-links">
            <a href={href("/privacy/")}>{t("Privacy policy")}</a>
            <a href={href("/terms/")}>{t("Terms")}</a>
            <a href={href("/releases/")}>{t("Release notes")}</a>
            <a href={sourceUrl}>GitHub</a>
            <a href={appStoreUrl}>App Store</a>
          </div>
          <span>{t("Not affiliated with The Browser Company")}</span>
        </div>
        <LanguageList />
      </footer>
    </main>
  );
}

/** The sections with the clips of a computer. */
function DesktopFeatures({ platform }: { platform: ClipPlatform }) {
  const { t: translate } = useSite();
  const t: Translate = (english, values) => withShortcuts(platform, translate(english, values));
  return (
    <>
      <section className="feature" id="spaces" aria-labelledby="calm-title">
        <h2 id="calm-title">{t("A browser that stays out of your way.")}</h2>
        <p className="sub">
          {rich(t("A <b>sidebar</b> instead of a tab strip, and nothing on screen but the page you came for."), bold)}
        </p>
        <Clip name="sidebar" platform={platform} label={t("⌘S hides the sidebar so the page fills the OpenArc window, then brings it back")} />
      </section>

      <section className="feature" aria-labelledby="spaces-title">
        <h2 id="spaces-title">{t("A Space for every side of you.")}</h2>
        <p className="sub">
          {rich(
            t(`Work, study and everything else in one window, each with its own pins, color and profile, using
              <b>Spaces</b>.`),
            bold,
          )}
        </p>
        <Clip
          name="spaces"
          platform={platform}
          label={t("A swipe moves from the orange Travel Space to blue Work, then to green Reading, each with its own tabs")}
        />
      </section>

      <section className="feature" aria-labelledby="command-title">
        <h2 id="command-title">{t("Everything is one keystroke away.")}</h2>
        <p className="sub">
          {rich(
            t("Press <b>⌘T</b> for tabs in every Space, your history, bookmarks and every command, ranked as you type."),
            bold,
          )}
        </p>
        <Clip
          name="command"
          platform={platform}
          label={t("⌘T opens the command bar, three letters find a tab in another Space, and Return switches to it")}
        />
      </section>

      <section className="feature" aria-labelledby="split-title">
        <h2 id="split-title">{t("Set it up your way.")}</h2>
        <p className="sub">
          {rich(
            t(`Arrange pages with <b>Split View</b>, color each Space, and drag only the buttons you want onto the
              <b>toolbar</b>.`),
            bold,
          )}
        </p>
        <Clip
          name="split"
          platform={platform}
          label={t("A page about Belém Tower flies in beside a Lisbon travel guide and docks as a Split View")}
        />
      </section>

      <section className="feature" aria-labelledby="stay-title">
        <h2 id="stay-title">{t("Stay right where you are.")}</h2>
        <p className="sub">{t("Preview links, restyle sites, and keep videos playing without losing your place.")}</p>
        <ul className="cards">
          {stayCards(t).map(({ name, title, text, label }) => (
            <li key={name}>
              <Clip label={label} name={name} platform={platform} />
              <h3>{title}</h3>
              <p>{text}</p>
            </li>
          ))}
        </ul>
      </section>
    </>
  );
}

/** The sections with the clips of a phone and a tablet. */
function MobileFeatures({ platform }: { platform: ClipPlatform }) {
  const { t } = useSite();
  return (
    <>
      <section className="feature" id="spaces" aria-labelledby="calm-title">
        <h2 id="calm-title">{t("A browser that stays out of your way.")}</h2>
        <p className="sub">{rich(t("The <b>bar</b> sits under your thumb. Swipe across it to change tabs."), bold)}</p>
        <Clip name="bar" platform={platform} label={t("Swipes across the bar at the bottom change one page for the next")} />
      </section>

      <section className="feature" aria-labelledby="spaces-title">
        <h2 id="spaces-title">{t("A Space for every side of you.")}</h2>
        <p className="sub">
          {rich(t("Hold the <b>tabs</b> button and swipe through your <b>Spaces</b>, each with its own tabs."), bold)}
        </p>
        <Clip name="spaces" platform={platform} label={t("Swipes move from one Space to the next, each with its own tabs")} />
      </section>

      <section className="feature" aria-labelledby="command-title">
        <h2 id="command-title">{t("Everything is one tap away.")}</h2>
        <p className="sub">
          {rich(t("Tap <b>+</b> and type a few letters to find an open tab or start a search."), bold)}
        </p>
        <Clip
          name="search"
          platform={platform}
          label={t("The + button opens the search, a few letters find an open tab, and a tap switches to it")}
        />
      </section>

      <section className="feature" aria-labelledby="tablet-title">
        <h2 id="tablet-title">{t("Room for every tab.")}</h2>
        <p className="sub">
          {rich(t("On a tablet your open tabs line up as a <b>grid</b>. Tap one to go back to it."), bold)}
        </p>
        <Clip
          name="tablet"
          platform={platform}
          label={t("The open tabs of a tablet turn into a grid, and a tap opens one of them")}
        />
      </section>

      <section className="feature" aria-labelledby="stay-title">
        <h2 id="stay-title">{t("Keep only what you need.")}</h2>
        <p className="sub">{t("Flick away the tabs you are done with, and read a page without the clutter.")}</p>
        <ul className="cards">
          {mobileCards(t).map(({ name, title, text, label }) => (
            <li key={name}>
              <Clip label={label} name={name} platform={platform} />
              <h3>{title}</h3>
              <p>{text}</p>
            </li>
          ))}
        </ul>
      </section>
    </>
  );
}

function ReleaseCard({ release, detailsUrl }: { release: Release; detailsUrl: string }) {
  const { language, t } = useSite();
  return (
    <article className="release-card">
      <div className="release-card-header">
        <div>
          <p className="release-date">{formatDate(language, release.publishedAt, "short") ?? t("Unpublished")}</p>
          <h3>{release.name}</h3>
        </div>
        <span className="release-channel">{t("Latest")}</span>
      </div>
      <ReleaseSummary release={release} detailsUrl={detailsUrl} />
    </article>
  );
}

/** The card shows the opening paragraphs of the notes, in English until they are translated; headings and lists after
 * them are on the release's page. */
function ReleaseSummary({ release, detailsUrl }: { release: Release; detailsUrl: string }) {
  const { t } = useSite();
  const translation = translatedLatestNotes(release.notes);
  const lines = (translation ?? release.notes).split("\n").map((line) => line.trim());
  const firstDetailIndex = lines.findIndex((line) => /^(#{1,6}|[-*])\s/.test(line));
  const summary = firstDetailIndex === -1 ? lines : lines.slice(0, firstDetailIndex);
  const paragraphs = summary.join("\n").split(/\n{2,}/).map((text) => text.trim()).filter(Boolean);

  return (
    <div className="release-notes">
      {paragraphs.length === 0 ? (
        <p>{t("Fixes and improvements.")}</p>
      ) : (
        paragraphs.map((text, index) => (
          <p dir={translation ? undefined : "ltr"} key={index} lang={translation ? undefined : "en"}>
            {renderInline(text)}
          </p>
        ))
      )}
      {firstDetailIndex !== -1 && (
        <a className="release-details-link" href={detailsUrl} aria-label={t("More about {release}", { release: release.name })}>
          {t("More")}
        </a>
      )}
    </div>
  );
}

function renderInline(text: string) {
  return text.split(/(`[^`]+`)/).map((part, index) =>
    part.startsWith("`") && part.endsWith("`") && part.length > 1 ? <code key={index}>{part.slice(1, -1)}</code> : part,
  );
}

export default App;
