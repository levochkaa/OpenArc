# Releasing

This covers the Mac app. The iOS app ships through TestFlight, see [ios-testflight.md](ios-testflight.md).

Releases are GitHub releases of `levochkaa/OpenArc`, served to the app by the server in `Backend` at `https://api.openarc.su`. The app reads its Sparkle feed from `https://api.openarc.su/appcast.xml`: the newest release that is not a pre-release, or with `?channel=beta`, which the Beta channel in Settings adds, the newest release of any kind. The server reads releases with `GITHUB_RELEASE_TOKEN` and proxies their downloads, so updates work while the repository is private. Publish with `--prerelease` to reach only the Beta channel.

Sparkle compares build numbers, so every release needs a higher `CURRENT_PROJECT_VERSION` in `project.yml` than any earlier release.

`MARKETING_VERSION` names the next stable release. The first pre-release after a stable release raises it once (`0.5.8` → `0.5.9`), and later pre-releases raise only `CURRENT_PROJECT_VERSION`. The stable release keeps that version and takes the next build number: for example, pre-releases `0.5.9` (23) and `0.5.9` (24), then release `0.5.9` (25), followed by pre-release `0.5.10`. A stable release here is a GitHub release that is not a pre-release, or the iOS version released on the App Store. The iOS app shares both numbers: once a version is released on the App Store, App Store Connect closes its train and TestFlight accepts no more builds of it. Beta App Review also fully reviews the first build of each version, while later builds of the same version usually skip it, so fewer versions mean fewer waits for external testers.

## Editions

Every stable and beta release publishes five app editions, each bundling a different set of engines. WebKit is a system framework, so every edition includes it.

| Edition | Engines besides WebKit | Archive and disk image | Appcast asset | Zip of 0.5.7 (20) |
| --- | --- | --- | --- | --- |
| `cef` | CEF | `OpenArc-CEF-<version>-<build>` | `appcast.xml` | 169 MB |
| `full` | CEF, the Chrome engine, Ladybird | `OpenArc-Full-<version>-<build>` | `appcast-full.xml` | 406 MB |
| `chrome` | the Chrome engine | `OpenArc-Chrome-<version>-<build>` | `appcast-chrome.xml` | about 178 MB |
| `ladybird` | Ladybird | `OpenArc-Ladybird-<version>-<build>` | `appcast-ladybird.xml` | 88 MB |
| `webkit` | none | `OpenArc-WebKit-<version>-<build>` | `appcast-webkit.xml` | 14 MB |

In a zip, CEF with its helpers takes about 152 MB, the Chrome engine 163 MB, Ladybird 74 MB, and the rest of the app about 15 MB. The `chrome` row is summed from those parts.

Every edition also carries the GPUI shell (`Contents/Frameworks/libopenarc_desktop.dylib`, [gpui-shell.md](gpui-shell.md)), which Settings ▸ General ▸ Interface switches to; it adds about 13 MB to each zip. The shell runs on CEF or the Chrome engine, and on WebKit in an edition without either.

`cef` is the standard edition. The website download button uses its disk image, and both channels serve it to apps that do not specify an edition (including all pre-edition builds). Its appcast is the release's main `appcast.xml`. The other editions are published on the GitHub release page. Pre-edition releases published one full bundle as `OpenArc-<version>-<build>`; the release index (`/v1/releases`) derives each asset's `edition` from its name and labels those `full`.

`full` is the default for local builds, Debug builds, and `./build.sh build`. A bundle without the `OpenArcEdition` Info.plist key is treated as `full`. Install the Full zip on a development Mac.

`script/release_edition.sh APP EDITION` turns a copy of a full Release bundle into an edition. It removes the excluded engines (paths are defined in `script/bundle_engines.sh`, which `script/stage_cef_bundle.sh` also stages from) and writes the edition to Info.plist as `OpenArcEdition`. The `chrome` edition keeps CEF's credits, which are Chromium's. `script/create_sparkle_release.sh` builds all editions unless `--editions` restricts the list. It aborts if the bundle is missing an engine an edition requires (`OPENARC_RELEASE_WITHOUT_CHROME_ENGINE=1` and `OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1` allow `full` to build without those engines; `chrome` and `ladybird` still abort, so omit them from `--editions` instead).

Settings ▸ General ▸ Edition selects which edition updates install; it defaults to the installed bundle's edition. The app appends `edition=<name>` to its feed URL for every edition except `cef`. The server returns that edition's appcast from the newest release in the channel that includes it: stable reads stable releases, and Beta reads the newest release of either kind. A channel without that edition yet receives an empty appcast; an unknown edition returns 400. When the chosen edition differs from the installed one, the app also appends `from=<installed edition>`. The server then omits deltas from the appcast (since they patch earlier builds of the chosen edition), and the app's version comparator treats the chosen edition's build of the installed version as newer, so the switch happens on the next update check rather than waiting for the next release.

Each edition uses its own Sparkle directory so its deltas are generated from its own earlier archives. `cef` uses `.build/releases/sparkle-updates` (or `SPARKLE_UPDATES_DIR`), where pre-edition archives live, so older apps still get deltas to `cef`. Other editions append `-<edition>` to that path, such as `sparkle-updates-webkit`. Sparkle names deltas `OpenArc<build>-<old build>.delta` in every edition, and a GitHub release allows only one asset per filename, so deltas are uploaded as `OpenArc-<Title>-<build>-<old build>.delta` and the uploaded appcast links those names. Files in the Sparkle directory keep Sparkle's original names for the next `generate_appcast` run; the EdDSA signature covers the delta's bytes, not its filename. The appcast embeds the release notes, and their `.md` file is uploaded once, with `cef`.

A bundle without CEF falls back to the Chrome engine if present, then to Ladybird if Ladybird's framework is present, and finally to WebKit ([chrome-engine.md](chrome-engine.md), [ladybird-engine.md](ladybird-engine.md), [webkit-engine.md](webkit-engine.md)).

Deploy the backend before the first release with editions. An older server ignores `edition` and `from` and serves `appcast.xml` (the `cef` appcast) to every edition.

## One-time setup

- A Developer ID Application certificate in the login keychain. Only the team's Account Holder can create one.
- Notarization credentials from an App Store Connect Team key with the Developer role. Store them with `xcrun notarytool store-credentials openarc-notary --key AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER`.
- The Sparkle EdDSA private key in the keychain under the account `OpenArc`. Its public key is `OPENARC_SPARKLE_PUBLIC_KEY` in `project.yml`.
- `gh`, signed in with access to the repository.
- A Release CEF export in `ThirdParty/cef/export`, built as [cef-build.md](cef-build.md) describes.

## Release notes

Notes are written for people who use the app, and their span depends on the release kind:

- A pre-release covers the changes since the release just before it, stable or pre-release.
- A stable release covers everything since the previous stable release, since stable-channel users install it straight from that one. Merge the pre-releases' notes in between and add anything they missed; drop fixes for bugs that appeared after the previous stable release, and describe a feature reworked across pre-releases in its final form. The notes say what changed, not which release they are measured from: no "since 0.5.0" or "the previous stable release".

Promoting an already published pre-release to stable (`gh release edit TAG --prerelease=false`) keeps its pre-release notes, so rewrite them in the same step: the release body (`gh release edit TAG --notes-file`), the `.md` asset, and the `<description>` of every edition's appcast asset, which embed the notes (download them with `gh release download`, replace the CDATA text, upload with `--clobber`). Also replace the edition copies of the `.md` in the local Sparkle directories, which `generate_appcast` reads again.

## Publishing

```bash
./script/create_sparkle_release.sh --repo levochkaa/OpenArc --notes notes.md
```

`--editions cef,webkit` publishes only those editions. Every release, `--prerelease` too, publishes all five by default.

The script:

1. Builds Release, or takes `--app`. `./build.sh build --release` builds the GPUI shell's library with `script/gpui_shell.sh build --release` (on the Linux build host when it answers, `OPENARC_GPUI_BUILD_HOST=local` on the Mac) and stages it stripped. The bundle must carry every engine the chosen editions ship: without the Chrome engine (which the build leaves out when its Chromium is not CEF's) the script stops unless `OPENARC_RELEASE_WITHOUT_CHROME_ENGINE=1`, and without Ladybird unless `OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1`. Without the GPUI shell it stops unless `OPENARC_RELEASE_WITHOUT_GPUI_SHELL=1`.

Then, for each edition, in `.build/releases/work/<tag>/<edition>`:

2. Copies the bundle and turns the copy into the edition with `script/release_edition.sh`.
3. Signs the copy with `script/sign_release_app.sh`: Developer ID, the hardened runtime, secure timestamps (the GPUI shell's library too), `Support/OpenArc-Distribution.entitlements` and the helper entitlements. Apple does not offer Sign in with Apple to Developer ID apps, so these builds leave it out. The script embeds a Developer ID provisioning profile for the app's bundle ID (`OPENARC_PROVISIONING_PROFILE`, or the first one found in `~/Library/MobileDevice/Provisioning Profiles` or Xcode's profiles) and adds the `<team>.<bundle ID>.webauthn` keychain group, which Touch ID passkeys need. Without a profile the group is left out, since macOS stops an app whose keychain group no profile allows, and passkeys fall back to a phone or a security key. Xcode makes the profile when it exports an archive with the `developer-id` method and automatic signing.
4. Notarizes and staples that copy.
5. Zips it and generates the appcast, with the notes embedded and download links through `https://api.openarc.su/downloads/`, and deltas from the earlier archives in the edition's Sparkle directory. Keep those directories between releases so later updates stay small.
6. Packs the same app into a disk image with `script/make_dmg.sh`: the app next to an `Applications` link, signed with the Developer ID, notarized and stapled. It is written to `.build/releases/work/<tag>`, outside the Sparkle directory, so updates keep using the zip while the website offers the disk image.
7. Last, uploads every edition's archive, disk image, appcast and deltas, and the cef edition's notes, to the GitHub release.

`--no-notarize` skips Developer ID signing and notarization, for local tests of the update flow: `script/release_edition.sh` signs each edition's app again with the identity the bundle had, and the disk image is unsigned. `--no-publish` uploads nothing. With `RELEASE_OUTPUT_DIR` and a throwaway key in `SPARKLE_ED_KEY_FILE`, a run writes nothing outside that directory and leaves the keychain's key alone:

```bash
RELEASE_OUTPUT_DIR=/tmp/openarc-release SPARKLE_ED_KEY_FILE=/tmp/ed_private.txt \
  ./script/create_sparkle_release.sh --app path/to/OpenArc.app --no-publish --no-notarize
```
