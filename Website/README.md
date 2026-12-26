# OpenArc Website

`https://openarcbrowser.app` serves the build in `dist`: the landing page, `/download/`, `/releases/`, `/privacy/`, `/terms/` and `/support/`, each in every language. Copy it to the server with `COPYFILE_DISABLE=1`.

To work on it:

```bash
npm install
npm run dev
npm test
npm run build
```

`PATH/index.html` is a page's template, `build/pages.tsx` has its title, description and content, and `vite.config.ts` writes the finished HTML. React takes over the landing and download pages in the browser; `/releases/` has a plain script; the legal pages (`src/legal`) need none.

## Languages

The site has the languages of the apps, the `*.lproj` folders in `Sources/Browser/Resources`. English has the plain addresses, which the apps and the stores link to; every other language has its code in front: `/ru/download/`. `src/i18n/choose.js` opens an English address in the language the visitor chose from the globe menu, else in their browser's.

To add or change a text, write it in English as `t("…")` and put its translation under that same English text in all of `strings/*.json`. `npm run build` and `npm test` stop and name every text a language lacks, has left over, or has with a lost link, value or number. Take names of buttons and settings from the app's `Localizable.strings` in the same language.

- The text stands in the call itself; `{name}` takes a value, `<b>…</b>` marks a part, see `rich` in `src/i18n/site.tsx`.
- The terminal example stays in English. The English privacy policy and terms prevail over their translations, and the pages say so.
- Notes of the stable releases from 0.6.0 on are translated in `notes/TAG/LANGUAGE.md`; older ones show in English. GitHub has the English text alone, and `en.md` is its exact copy: a translation shows only while the two match, so edit both together. The build warns when the latest stable release's notes are not translated, and it stops at a translation that is missing, or lost a line, code, link or number.
- A new language of the apps goes into `src/i18n/languages.ts`, `strings/` and every folder of `notes/`; the check fails until it does.
- Use logical CSS (`margin-inline-start`, `inset-inline-end`): Arabic, Hebrew and Urdu run right to left. `src/i18n/language.css` has what each script needs. After a change look at German, Arabic, Malayalam and Chinese at 360 px.

## Pages

`download/index.html` is the download page, `https://openarcbrowser.app/download/`: every stable installer with the visitor's own marked, the newest stable Android APK among them. Edition, under the computers, switches their files from Chrome's to Ladybird's, WebKit's or Full's (`src/download/EditionChoice.tsx`). Android visitors see the APK first. The buttons on the landing page download that one directly and link here for the rest. The path is not `/downloads/`, which the server proxies to the API's release files; the server must not redirect `/download` elsewhere.

"Install from a terminal" on that page lists the commands of `src/download/PackageManagers.tsx`. They work only once the packages are published ([Package managers](../docs/releasing.md#package-managers)), so publish before deploying the page.

The clips in `public/videos` are staged: captures of OpenArc's own windows, moved in 3D on a flat color. Each one loops, its poster (`NAME-poster.webp`) is its first frame, and it plays only while in view. The clip at the top loads with the page, the others a screen before they are reached. Each device has clips of its own: the Mac's are in the folder itself, the rest in `windows`, `linux`, `ios` and `android`, all captured in the app on that system. The landing page shows the set of the visitor's device, as the download button does (`src/clipPlatform.ts`), and the buttons under the first clip switch to another. Phones and tablets have other clips and texts than computers. Every clip has two files: `NAME-av1.mp4`, and `NAME-hevc.mp4` for Safari on devices without an AV1 decoder. Keep them near 0.5 MB: no grain in the picture, no sound.

Keep SVG filters and CSS gradients out of the page's backgrounds: the browser builds a GPU shader for each when it scrolls into view, and a first visit freezes there. `src/texture.css` has the grain and the zigzag as ready tiles. Keep colors in CSS, not in a tile, or dark modes leave them behind: the zigzag tile is only a mask.

The video in the `pip` clips is NASA's "Aurora Australis as seen from ISS" (SVS 31281), in the public domain; the pages shown on computers are from Wikipedia, Wikivoyage and MDN. The pages on phones and tablets are our own, made for the clips.

`public/og-image.png` is the link preview: the 1200x630 picture X and messengers show for a link to any page, in every language. `card/index.html` is its source, with captures of OpenArc on a Mac, an iPad, an iPhone and an Android phone; the build leaves `card` out. To take it again on a Mac, for its rounded system font:

```bash
agent-browser --allow-file-access open "file://$PWD/card/index.html"
agent-browser set viewport 1200 630
agent-browser screenshot "$PWD/public/og-image.png"
```

`releases/index.html` is the release notes page, `https://openarcbrowser.app/releases`: every stable release, newest first, one with the APK alone marked "Android", under its version's anchor (`#0.5.12`), which the app's "See what's new" card opens. Betas are on GitHub alone: the anchor of one leads to its release there. `src/releases/render.ts` renders the list into the page at build time (`OPENARC_RELEASES_JSON`, else the API) and again in the browser from the API. `script/website.sh releases` builds it from the GitHub releases and uploads that page alone, in every language; the release script runs it ([releasing.md](../docs/releasing.md#release-notes-page)).

The landing page loads releases from `VITE_RELEASES_API_URL`, defaulting to `https://api.openarcbrowser.app/v1/releases`, served by `Backend`. Download buttons take the latest stable release, or GitHub's latest release, which skips pre-releases, while there is none; on Android they take the newest stable release with an `OpenArc-Android-*-arm64.apk`. No beta appears on the page. The page shows the summary of the latest stable release for computers, not of one with the APK alone, linked to its notes on `/releases/`, and hides that section until the first one ships.
