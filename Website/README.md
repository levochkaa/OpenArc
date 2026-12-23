# OpenArc Website

`https://openarcbrowser.app` serves the build in `dist`: the React landing page from `src` and the static pages `public/privacy`, `public/support` and `public/terms`. Copy it to the server with `COPYFILE_DISABLE=1`.

To work on the landing page:

```bash
npm install
npm run dev
npm run build
```

`download/index.html` is the download page, `https://openarcbrowser.app/download/`: every stable installer with the visitor's own marked, and the newest Android APK, a beta included, with how to install it. Android visitors see the APK first. The buttons on the landing page download that one directly and link here for the rest. The path is not `/downloads/`, which the server proxies to the API's release files; the server must not redirect `/download` elsewhere.

"Install from a terminal" on that page lists the commands of `src/download/PackageManagers.tsx`. They work only once the packages are published ([Package managers](../docs/releasing.md#package-managers)), so publish before deploying the page.

The clips in `public/videos` are staged: captures of OpenArc's own windows, moved in 3D on a flat color. Each one loops, its poster (`NAME-poster.webp`) is its first frame, and it plays only while in view. The clip at the top loads with the page, the others a screen before they are reached. Every clip has two files: `NAME-av1.mp4`, and `NAME-hevc.mp4` for Safari on devices without an AV1 decoder. Keep them near 0.5 MB: no grain in the picture, no sound.

Keep SVG filters and CSS gradients out of the page's backgrounds: the browser builds a GPU shader for each when it scrolls into view, and a first visit freezes there. `src/texture.css` has the grain and the zigzag as ready tiles. Keep colors in CSS, not in a tile, or dark modes leave them behind: the zigzag tile is only a mask.

The video in the `pip` clip is NASA's "Aurora Australis as seen from ISS" (SVS 31281), in the public domain; the pages shown are from Wikipedia, Wikivoyage and MDN.

`releases/index.html` is the release notes page, `https://openarcbrowser.app/releases`: every published release, newest first, under its version's anchor (`#0.5.12`), which the app's "See what's new" card opens. `src/releases/render.ts` renders the list into the page at build time (`OPENARC_RELEASES_JSON`, else the API) and again in the browser from the API. `script/website.sh releases` builds it from the GitHub releases and uploads that page alone; the release script runs it ([releasing.md](../docs/releasing.md#release-notes-page)).

The landing page loads releases from `VITE_RELEASES_API_URL`, defaulting to `https://api.openarcbrowser.app/v1/releases`, served by `Backend`. Download buttons take the latest stable release, or GitHub's latest release, which skips pre-releases, while there is none; on Android they take the newest release with an `OpenArc-Android-*-arm64.apk`, betas included. No other beta appears on the page. The page shows the latest stable release's summary, linked to its notes on `/releases/`, and hides that section until the first one ships.
