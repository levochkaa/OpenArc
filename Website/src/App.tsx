import { releaseUrl } from "./releases/url";
import { useEffect, useRef, useState } from "react";
import { appStoreUrl, LogoMark, sourceUrl, Topbar } from "./Topbar";
import { downloadPageUrl } from "./releases/download";
import type { Release } from "./releases/render";
import { useReleases } from "./releases/useReleases";

const releaseDateFormatter = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  year: "numeric",
});
const shownReleaseCount = 3;

export { appStoreDevice } from "./releases/download";

const importItems = [
  "Spaces and pinned tabs",
  "Bookmarks",
  "Passwords",
  "History",
  "Sign-ins",
  "Extensions",
];

const agentLines = [
  ["$ openarc open github.com/pulls", ""],
  ["$ openarc snapshot -i", ""],
  ["", '- link "Merge queue" [ref=e4]'],
  ["", '- button "Review" [ref=e9]'],
  ["$ openarc click @e9", ""],
  ["$ openarc signin", ""],
  ["", "OpenArc asks you. The agent never sees the password."],
];

const facts = [
  ["Your Arc, imported in a minute.", "Import"],
  ["Chrome extensions just work.", "Extensions"],
  ["Passkeys with Touch ID or your phone.", "Passkeys"],
  ["Every command in one bar.", "⌘T"],
];

function usePrefersReducedMotion() {
  const [reduced] = useState(
    () => typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true,
  );
  return reduced;
}

const stayCards = [
  {
    name: "peek",
    title: "Peek",
    text: "Shift-click a link to open a card. Escape closes it, ⌘O keeps the tab.",
    label: "A Shift-click on Cascais in a Lisbon travel guide opens its page in a card, which scrolls and closes again",
  },
  {
    name: "boost",
    title: "Boosts",
    text: "Change a site's colors and fonts, and it stays that way next time.",
    label: "The Boost panel gives a Wikipedia article a new font, drags its color from sand through pink to blue, turns it dark, then resets it",
  },
  {
    name: "pip",
    title: "Picture in Picture",
    text: "Leave a playing video and it pops out. Return to put it back.",
    label: "Switching to another tab lifts a playing video of an aurora out of the window, and switching back puts it in its page",
  },
];

/** A clip staged from captures of OpenArc itself. It plays only while in view, and not at all for people who ask for less motion. */
function Clip({ name, label }: { name: string; label: string }) {
  const reduced = usePrefersReducedMotion();
  const video = useRef<HTMLVideoElement>(null);
  const [stopped, setStopped] = useState(false);
  useEffect(() => {
    const element = video.current;
    if (!element || reduced || stopped || typeof IntersectionObserver === "undefined") {
      return;
    }
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry.isIntersecting) {
          // Low Power Mode may refuse to play; the poster stays then.
          element.play().catch(() => {});
        } else {
          element.pause();
        }
      },
      { threshold: 0.25 },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
      element.pause();
    };
  }, [reduced, stopped]);

  return (
    <div className={`clip clip-${name}`}>
      <video
        aria-label={label}
        controls={reduced}
        loop
        muted
        playsInline
        poster={`/videos/${name}.jpg`}
        preload="none"
        ref={video}
        src={`/videos/${name}.mp4`}
      />
      {!reduced && (
        <button
          aria-label={stopped ? "Play this clip" : "Pause this clip"}
          type="button"
          onClick={() => setStopped(!stopped)}
        >
          <svg aria-hidden="true" viewBox="0 0 16 16">
            <path d={stopped ? "M4 2.5v11l9-5.5z" : "M4 3h3v10H4zM9 3h3v10H9z"} />
          </svg>
        </button>
      )}
    </div>
  );
}

function App() {
  const { stableReleases, primary } = useReleases();
  const latestDownloadUrl = releaseUrl(primary.url);
  const hasReleases = stableReleases.length > 0;

  return (
    <main>
      <section className="hero" aria-labelledby="hero-title">
        <Topbar downloadUrl={latestDownloadUrl} />
        <div className="hero-copy" id="top">
          <a className="ticket" href={appStoreUrl}>
            <img alt="" height={48} src="/app-icon.png" width={48} />
            <span>
              <strong>OpenArc for iPhone and iPad is out now!</strong>
              <span>Download it on the App Store →</span>
            </span>
          </a>
          <h1 id="hero-title">
            <span className="quote-mark" aria-hidden="true">
              “
            </span>
            The browser you loved, still open.
            <span className="quote-mark" aria-hidden="true">
              ”
            </span>
          </h1>
          <p className="hero-byline">Free · Open source · Mac, Windows, Linux, iPhone and iPad</p>
          <div className="hero-actions" aria-label="Download actions">
            <a className="button" href={latestDownloadUrl}>
              {primary.label ? `Download for ${primary.label}` : "Choose a download"}
            </a>
            {primary.label && <a className="text-action" href={downloadPageUrl}>All downloads</a>}
          </div>
        </div>
        <svg className="stamp" viewBox="0 0 220 120" aria-hidden="true">
          <ellipse cx="110" cy="60" rx="104" ry="52" />
          <text x="110" y="56">OPEN SOURCE</text>
          <text x="110" y="76">FREE TO USE</text>
        </svg>
        <div className="hero-shot">
          <img
            alt="Three OpenArc windows, one for each Space: Travel in orange, Work in blue and Reading in green"
            fetchPriority="high"
            height={1382}
            src="/videos/hero.webp"
            width={2160}
          />
        </div>
        <a className="more" href="#spaces">
          More
          <br />
          Details
        </a>
      </section>
      <div className="zigzag zigzag-top" aria-hidden="true" />

      <section className="feature" id="spaces" aria-labelledby="calm-title">
        <h2 id="calm-title">A browser that stays out of your way.</h2>
        <p className="sub">
          A <strong>sidebar</strong> instead of a tab strip, and nothing on screen but the page you came for.
        </p>
        <Clip name="sidebar" label="⌘S hides the sidebar so the page fills the OpenArc window, then brings it back" />
      </section>

      <section className="feature" aria-labelledby="spaces-title">
        <h2 id="spaces-title">A Space for every side of you.</h2>
        <p className="sub">
          Work, study and everything else in one window, each with its own pins, color and profile, using{" "}
          <strong>Spaces</strong>.
        </p>
        <Clip name="spaces" label="A swipe moves from the orange Travel Space to blue Work, then to green Reading, each with its own tabs" />
      </section>

      <section className="feature" aria-labelledby="command-title">
        <h2 id="command-title">Everything is one keystroke away.</h2>
        <p className="sub">
          Press <strong>⌘T</strong> for tabs in every Space, your history, bookmarks and every command, ranked as you
          type.
        </p>
        <Clip
          name="command"
          label="⌘T opens the command bar, three letters find a tab in another Space, and Return switches to it"
        />
      </section>

      <section className="feature" aria-labelledby="split-title">
        <h2 id="split-title">Set it up your way.</h2>
        <p className="sub">
          Arrange pages with <strong>Split View</strong>, color each Space, and drag only the buttons you want onto the{" "}
          <strong>toolbar</strong>.
        </p>
        <Clip name="split" label="A page about Belém Tower flies in beside a Lisbon travel guide and docks as a Split View" />
      </section>

      <section className="feature" aria-labelledby="stay-title">
        <h2 id="stay-title">Stay right where you are.</h2>
        <p className="sub">Preview links, restyle sites, and keep videos playing without losing your place.</p>
        <ul className="cards">
          {stayCards.map(({ name, title, text, label }) => (
            <li key={name}>
              <Clip label={label} name={name} />
              <h3>{title}</h3>
              <p>{text}</p>
            </li>
          ))}
        </ul>
      </section>

      <section className="feature" aria-labelledby="import-title">
        <h2 id="import-title">Bring your Arc with you.</h2>
        <p className="sub">
          The welcome window finds <strong>Arc</strong>, <strong>Chrome</strong> and <strong>Dia</strong> and copies
          what you pick. Your other browser stays exactly as it was.
        </p>
        <ul className="checklist">
          {importItems.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      </section>

      <section className="feature" id="agents" aria-labelledby="agents-title">
        <h2 id="agents-title">Lend it to an agent.</h2>
        <p className="sub">
          Agents can open, read and click through the <strong>openarc</strong> command or its MCP server, with your
          sign-ins. Passwords are typed by the browser after you agree, and never reach the agent.
        </p>
        <pre className="terminal" aria-label="An agent using the openarc command">
          {agentLines.map(([command, output]) => (
            <span className={command ? "terminal-command" : "terminal-output"} key={command + output}>
              {command || output}
              {"\n"}
            </span>
          ))}
        </pre>
      </section>

      <section className="feature feature-last" aria-labelledby="own-title">
        <h2 id="own-title">The comfort of owning it.</h2>
        <p className="sub">
          OpenArc is open source and needs no account. Your tabs, history and passwords stay on your device.
        </p>
        <a className="text-link" href={sourceUrl}>
          Read the source →
        </a>
      </section>

      <div className="zigzag zigzag-cream-top" aria-hidden="true" />
      <section className="facts" aria-label="What comes with it">
        <div className="facts-icons" aria-hidden="true">
          <span>✦</span>
          <span>♥</span>
          <span>☺</span>
        </div>
        <div className="facts-grid">
          {facts.map(([text, tag]) => (
            <figure key={tag}>
              <p>{text}</p>
              <figcaption>{tag}</figcaption>
            </figure>
          ))}
        </div>
      </section>

      {hasReleases && (
        <section className="releases" id="releases" aria-labelledby="releases-title">
          <div className="section-heading">
            <h2 id="releases-title">What’s new.</h2>
          </div>
          <ReleaseList releases={stableReleases} />
          <div className="release-more">
            <a className="text-link" href="/releases/">
              All releases →
            </a>
          </div>
        </section>
      )}

      <footer className="site-footer">
        <div className="zigzag zigzag-blue-top" aria-hidden="true" />
        <section className="download" aria-labelledby="download-title">
          <h2 id="download-title">
            Make yourself at <em>home</em> again.
          </h2>
          <div className="download-actions">
            {primary.label && <a className="button" href={latestDownloadUrl}>Download latest</a>}
            <a className="text-action" href={downloadPageUrl}>All downloads</a>
          </div>
        </section>
        <div className="footer-row">
          <LogoMark />
          <div className="footer-links">
            <a href="/privacy/">Privacy policy</a>
            <a href="/terms/">Terms</a>
            <a href="/releases/">Release notes</a>
            <a href={sourceUrl}>GitHub</a>
            <a href={appStoreUrl}>App Store</a>
          </div>
          <span>Not affiliated with The Browser Company</span>
        </div>
      </footer>
    </main>
  );
}

function ReleaseList({ releases }: { releases: Release[] }) {
  const [showsAll, setShowsAll] = useState(false);
  const shownReleases = showsAll ? releases : releases.slice(0, shownReleaseCount);

  return (
    <>
      <div className="release-grid">
        {shownReleases.map((release) => (
          <article className="release-card" key={release.id}>
            <div className="release-card-header">
              <div>
                <p className="release-date">{formatReleaseDate(release.publishedAt)}</p>
                <h3>{release.name}</h3>
              </div>
              {release.isLatestStable && <span className="release-channel">Latest</span>}
            </div>
            <ReleaseNotes notes={release.notes} />
          </article>
        ))}
      </div>
      {!showsAll && releases.length > shownReleaseCount && (
        <div className="release-more">
          <button className="text-link" type="button" onClick={() => setShowsAll(true)}>
            Show {releases.length - shownReleaseCount} more
          </button>
        </div>
      )}
    </>
  );
}

/** Release notes are Markdown with `##` headings, `-` lists and `code`; nothing else is rendered. */
function ReleaseNotes({ notes }: { notes: string }) {
  const blocks: ReleaseNotesBlock[] = [];
  notes.split("\n").forEach((rawLine) => {
    const line = rawLine.trim();
    const last = blocks.at(-1);
    if (!line) {
      blocks.push({ kind: "paragraph", lines: [] });
    } else if (/^#{1,6}\s/.test(line)) {
      blocks.push({ kind: "heading", lines: [line.replace(/^#+\s+/, "")] });
    } else if (/^[-*]\s/.test(line)) {
      const item = line.replace(/^[-*]\s+/, "");
      if (last?.kind === "list") {
        last.lines.push(item);
      } else {
        blocks.push({ kind: "list", lines: [item] });
      }
    } else if (last?.kind === "paragraph") {
      last.lines.push(line);
    } else {
      blocks.push({ kind: "paragraph", lines: [line] });
    }
  });
  const shownBlocks = blocks.filter((block) => block.lines.length > 0);
  const [showsDetails, setShowsDetails] = useState(false);

  if (shownBlocks.length === 0) {
    return <p className="release-notes">Fixes and improvements.</p>;
  }

  // The card shows the opening summary; headings and lists after it wait behind More.
  const firstDetailIndex = shownBlocks.findIndex((block) => block.kind !== "paragraph");
  const summaryBlocks = firstDetailIndex === -1 ? shownBlocks : shownBlocks.slice(0, firstDetailIndex);
  const detailBlocks = firstDetailIndex === -1 ? [] : shownBlocks.slice(firstDetailIndex);

  return (
    <div className="release-notes">
      {summaryBlocks.length === 0 ? <p>Fixes and improvements.</p> : renderBlocks(summaryBlocks, "summary")}
      {showsDetails && renderBlocks(detailBlocks, "details")}
      {detailBlocks.length > 0 && (
        <button
          aria-expanded={showsDetails}
          className="release-details-toggle"
          type="button"
          onClick={() => setShowsDetails((shows) => !shows)}
        >
          {showsDetails ? "Less" : "More"}
        </button>
      )}
    </div>
  );
}

type ReleaseNotesBlock = { kind: "heading" | "list" | "paragraph"; lines: string[] };

function renderBlocks(blocks: ReleaseNotesBlock[], keyPrefix: string) {
  return blocks.map((block, blockIndex) => {
    const index = `${keyPrefix}-${blockIndex}`;
    if (block.kind === "heading") {
      return <h4 key={index}>{renderInline(block.lines[0])}</h4>;
    }
    if (block.kind === "list") {
      return (
        <ul key={index}>
          {block.lines.map((item, itemIndex) => (
            <li key={itemIndex}>{renderInline(item)}</li>
          ))}
        </ul>
      );
    }
    return <p key={index}>{renderInline(block.lines.join(" "))}</p>;
  });
}

function renderInline(text: string) {
  return text.split(/(`[^`]+`)/).map((part, index) =>
    part.startsWith("`") && part.endsWith("`") && part.length > 1 ? <code key={index}>{part.slice(1, -1)}</code> : part,
  );
}

function formatReleaseDate(value: string | null) {
  if (!value) {
    return "Unpublished";
  }

  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return "Unpublished";
  }

  return releaseDateFormatter.format(date);
}

export default App;
