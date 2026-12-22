# OpenArc Website

`https://openarcbrowser.app` serves the build in `dist`: the React landing page from `src` and the static pages `public/privacy`, `public/support` and `public/terms`. Copy it to the server with `COPYFILE_DISABLE=1`.

To work on the landing page:

```bash
npm install
npm run dev
npm run build
```

`download/index.html` is the download page, `https://openarcbrowser.app/download/`: one screen with every stable installer, the visitor's own marked. The buttons on the landing page download that one directly and link here for the rest. The path is not `/downloads/`, which the server proxies to the API's release files; the server must not redirect `/download` elsewhere.

`releases/index.html` is the release notes page, `https://openarcbrowser.app/releases`: every published release, newest first, under its version's anchor (`#0.5.12`), which the app's "See what's new" card opens. `src/releases/render.ts` renders the list into the page at build time (`OPENARC_RELEASES_JSON`, else the API) and again in the browser from the API. `script/website.sh releases` builds it from the GitHub releases and uploads that page alone; the release script runs it ([releasing.md](../docs/releasing.md#release-notes-page)).

The landing page loads releases from `VITE_RELEASES_API_URL`, defaulting to `https://api.openarcbrowser.app/v1/releases`, served by `Backend`. Download buttons take the latest stable release, or GitHub's latest release, which skips pre-releases, while there is none; betas never appear on the page. The release list shows stable releases only, three at first, and stays hidden until the first one ships.
