# Chromium

OpenArc's Chrome engine: Chrome's own framework (macOS) or executable (Windows, Linux) built from a plain Chromium
checkout with OpenArc's changes. [docs/chrome-engine.md](../docs/chrome-engine.md) describes the engine,
[docs/chromium-build.md](../docs/chromium-build.md) how it is built.

- `VERSION`: the Chromium tag every target builds, one line (`158.0.8127.108`). The update automation moves it
  ([docs/chromium-updates.md](../docs/chromium-updates.md)).
- `engine/`: the layer (`openarc/`, linked into Chrome as `//openarc:core`), its hooks, branding, and the patches to
  Chrome's own code (`patches/series` lists them in order, with the targets a patch is for when it is not for all).
  `engine/apply.sh <src>` puts all of it into a checkout.
- `chromium_src/`: full copies of Chromium files with OpenArc's changes, at the tag of `VERSION`, copied over the
  tree by `apply.sh`. A file of OpenArc's own (`openarc_boost_colors.*`) sits beside them.
