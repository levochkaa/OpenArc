# Releasing

This covers the Mac app. The iOS app ships through TestFlight, see [ios-testflight.md](ios-testflight.md).

Releases are GitHub releases of `levochkaa/OpenArc`, served to the app by the server in `Backend` at `https://api.openarc.su`. The app reads its Sparkle feed from `https://api.openarc.su/appcast.xml`: the newest release that is not a pre-release, or with `?channel=beta`, which the Beta channel in Settings adds, the newest release of any kind. The server reads releases with `GITHUB_RELEASE_TOKEN` and proxies their downloads, so updates work while the repository is private. Publish with `--prerelease` to reach only the Beta channel.

Sparkle compares build numbers, so every release needs a higher `CURRENT_PROJECT_VERSION` in `project.yml` than any earlier release.

## Editions

A stable release publishes several editions of the app, each a bundle with a different set of engines. WebKit is the system's framework, so every edition has it.

| Edition | Engines besides WebKit | Archive and disk image | Appcast asset | Zip of 0.5.7 (20) |
| --- | --- | --- | --- | --- |
| `full` | CEF, the Chrome engine, Ladybird | `OpenArc-<version>-<build>` | `appcast.xml` | 406 MB |
| `cef` | CEF | `OpenArc-CEF-<version>-<build>` | `appcast-cef.xml` | 169 MB |
| `chromium` | CEF, the Chrome engine | `OpenArc-Chromium-<version>-<build>` | `appcast-chromium.xml` | 332 MB |
| `ladybird` | Ladybird | `OpenArc-Ladybird-<version>-<build>` | `appcast-ladybird.xml` | 88 MB |
| `webkit` | none | `OpenArc-WebKit-<version>-<build>` | `appcast-webkit.xml` | 14 MB |

In a zip, CEF with its helpers takes about 152 MB, the Chrome engine 163 MB, Ladybird 74 MB, and the rest of the app about 15 MB.

`full` is what every build is: local and Debug builds, `./build.sh build`, and every beta. Pre-releases ship only `full`, stable releases all five. `script/release_edition.sh APP EDITION` turns a copy of a full Release bundle into an edition: it removes the engines the edition leaves out (the paths are in `script/bundle_engines.sh`, which `script/stage_cef_bundle.sh` stages from too) and writes the edition into Info.plist as `OpenArcEdition`. A bundle without the key is `full`.

An edition keeps updating within itself. The app adds `edition=<name>` to its feed URL for every edition but `full`, and the server answers with `appcast-<edition>.xml` from the newest stable release that carries it, or with an empty appcast while none does. The Beta channel serves the full appcast to every edition, since betas ship only `full`: a person who picks Beta in an edition moves to the full one with the next beta. An unknown edition is a 400.

Each edition has its own Sparkle directory, so its deltas come from its own earlier archives: `full` keeps `.build/releases/sparkle-updates` (or `SPARKLE_UPDATES_DIR`) and the names releases had before editions, which installed apps read, and another edition uses that path with `-<edition>` added, such as `sparkle-updates-webkit`. Sparkle names deltas `OpenArc<build>-<old build>.delta` in every edition, and a GitHub release holds one asset per name, so another edition's deltas go up as `OpenArc-<Title>-<build>-<old build>.delta`, and the uploaded copy of its appcast links those names. The files in the Sparkle directory keep Sparkle's names, which `generate_appcast` looks for next time; the EdDSA signature covers a delta's bytes, not its name.

The release index (`/v1/releases`) gives each asset its `edition`, from its name. The website's download buttons take the full edition's disk image; the others are on the GitHub release page.

A bundle without CEF runs on WebKit, or on Ladybird when it carries Ladybird's framework and the setting or `--openarc-engine=ladybird` picks it ([webkit-engine.md](webkit-engine.md), [ladybird-engine.md](ladybird-engine.md)).

## One-time setup

- A Developer ID Application certificate in the login keychain. Only the team's Account Holder can create one.
- Notarization credentials from an App Store Connect Team key with the Developer role. Store them with `xcrun notarytool store-credentials openarc-notary --key AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER`.
- The Sparkle EdDSA private key in the keychain under the account `OpenArc`. Its public key is `OPENARC_SPARKLE_PUBLIC_KEY` in `project.yml`.
- `gh`, signed in with access to the repository.
- A Release CEF export in `ThirdParty/cef/export`, built as [cef-build.md](cef-build.md) describes.

## Publishing

```bash
./script/create_sparkle_release.sh --repo levochkaa/OpenArc --notes notes.md
```

`--editions full,webkit` publishes only those editions. A stable release publishes all five by default; `--prerelease` takes only `full`.

The script:

1. Builds Release, or takes `--app`. The bundle must carry every engine the chosen editions ship: without the Chrome engine (which the build leaves out when its Chromium is not CEF's) the script stops unless `OPENARC_RELEASE_WITHOUT_CHROME_ENGINE=1`, and without Ladybird unless `OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1`.

Then, for each edition, in `.build/releases/work/<tag>/<edition>`:

2. Copies the bundle and turns the copy into the edition with `script/release_edition.sh`.
3. Signs the copy with `script/sign_release_app.sh`: Developer ID, the hardened runtime, secure timestamps, `Support/OpenArc-Distribution.entitlements` and the helper entitlements. Apple does not offer Sign in with Apple to Developer ID apps, so these builds leave it out. The script embeds a Developer ID provisioning profile for the app's bundle ID (`OPENARC_PROVISIONING_PROFILE`, or the first one found in `~/Library/MobileDevice/Provisioning Profiles` or Xcode's profiles) and adds the `<team>.<bundle ID>.webauthn` keychain group, which Touch ID passkeys need. Without a profile the group is left out, since macOS stops an app whose keychain group no profile allows, and passkeys fall back to a phone or a security key. Xcode makes the profile when it exports an archive with the `developer-id` method and automatic signing.
4. Notarizes and staples that copy.
5. Zips it and generates the appcast, with the notes embedded and download links through `https://api.openarc.su/downloads/`, and deltas from the earlier archives in the edition's Sparkle directory. Keep those directories between releases so later updates stay small.
6. Packs the same app into a disk image with `script/make_dmg.sh`: the app next to an `Applications` link, signed with the Developer ID, notarized and stapled. It is written to `.build/releases/work/<tag>`, outside the Sparkle directory, so updates keep using the zip while the website offers the disk image.
7. Last, uploads every edition's archive, disk image, appcast and deltas, and the full edition's notes, to the GitHub release.

`--no-notarize` skips Developer ID signing and notarization, for local tests of the update flow: `script/release_edition.sh` signs each edition's app again with the identity the bundle had, and the disk image is unsigned. `--no-publish` uploads nothing. With `RELEASE_OUTPUT_DIR` and a throwaway key in `SPARKLE_ED_KEY_FILE`, a run writes nothing outside that directory and leaves the keychain's key alone:

```bash
RELEASE_OUTPUT_DIR=/tmp/openarc-release SPARKLE_ED_KEY_FILE=/tmp/ed_private.txt \
  ./script/create_sparkle_release.sh --app path/to/OpenArc.app --no-publish --no-notarize
```
