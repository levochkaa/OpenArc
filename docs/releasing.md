# Releasing

This covers the Mac app, the Windows app in **Windows**, the Linux app in **Linux** and the Android app in **Android** below, and Homebrew, the AUR, Nix and Flatpak in **Package managers**. The iOS app ships through TestFlight, see [ios-testflight.md](ios-testflight.md).

Releases are GitHub releases of `levochkaa/OpenArc`, served to the app by the server in `Backend` at `https://api.openarcbrowser.app`. The app reads its Sparkle feed from `https://api.openarcbrowser.app/appcast.xml?edition=<edition>` ([Editions](#editions)): the newest release that is not a pre-release, or with `channel=beta`, which the Beta channel in Settings adds, the newest release of any kind. The server reads the list of releases with `GITHUB_RELEASE_TOKEN`, so updates work while the repository is private, and sends downloads to the CDN ([Where the files are](#where-the-files-are)). Publish with `--prerelease` to reach only the Beta channel.

Sparkle compares build numbers, so every release needs a higher `CURRENT_PROJECT_VERSION` in `project.yml` than any earlier release.

A downloaded update installs when the app quits, from the update toast's Restart, or on its own while the computer
is idle: once the screen saver has run, the screen has been locked or the displays have slept for a minute
(`idle_install` in the core), and no tab plays media, has a video in Picture in Picture or records the camera,
microphone, screen or a tab, and no download is under way, the app installs it and relaunches. On the Mac `BrowserIdleMonitor` watches the screen saver, the lock and
display sleep and `BrowserUpdateController` calls Sparkle's install-now handler; the GPUI shell there reports whether
its tabs play to the same controller. The Windows and Linux updaters ask every 15 seconds while an update waits
([Updates](#updates) below). Checks of the flow: `OPENARC_TEST_IDLE_NOTIFICATIONS=1` lets a Mac copy take the
distributed notifications `com.levochkaa.OpenArc.test.idleDidStart` and `idleDidStop` as idle,
`OPENARC_TEST_UPDATES_ANY_NETWORK=1` lets it update automatically off Wi-Fi, and the shell's control file has
`idle on|off` and `media` on Windows and Linux.

A build put over the app by hand while it runs is not an update Sparkle knows of: the running Chrome engine starts
its page processes from its framework's version folder, which the new bundle no longer has, so no new page starts.
`BrowserBundleReplacement` watches that folder (and looks again when the app comes forward and when a page's process
goes away); once it is gone the update toast shows New OpenArc Version Available with Restart and Update, which
relaunches into the app now on disk, and a crash page says the same in place of "Tab crashed" and its error code.
That Restart, like an update's, quits without Warn Before Quitting's question. Install by hand only
after quitting the app.

`MARKETING_VERSION` names the next stable release. The first pre-release after a stable release raises it once (`0.5.8` → `0.5.9`), and later pre-releases raise only `CURRENT_PROJECT_VERSION`. The stable release keeps that version and takes the next build number: for example, pre-releases `0.5.9` (23) and `0.5.9` (24), then release `0.5.9` (25), followed by pre-release `0.5.10`. A stable release here is a GitHub release that is not a pre-release, or the iOS version released on the App Store. The iOS app shares both numbers: once a version is released on the App Store, App Store Connect closes its train and TestFlight accepts no more builds of it. Beta App Review also fully reviews the first build of each version, while later builds of the same version usually skip it, so fewer versions mean fewer waits for external testers.

One release can carry every platform's files. For a Beta of the desktop platforms at once (and Android, when Chromium moved), from a draft that goes public when the last file is in, follow step 5 of the `engine-update` skill (`.claude/skills/engine-update/SKILL.md`); the sections below explain each script.

## Where the files are

Every file of a release goes to the bucket `openarc-releases` (DigitalOcean Spaces, fra1) as `<tag>/<file>`, behind the CDN `https://openarc-releases.fra1.cdn.digitaloceanspaces.com`: installers of all editions, archives, deltas, feeds, `.zsync` files and notes. The GitHub release holds the version, the notes and a copy of the default edition's installers, the APK and the checksums, for people who download there and for Homebrew, the AUR, Nix and Flatpak.

The apps, the website, apt and dnf download through `https://api.openarcbrowser.app/downloads/<file>`. The server puts the bucket's files with the GitHub release of the same tag and answers with the file's address on the CDN; a file the bucket lacks comes from GitHub. That is so for the main installers of releases before 0.6.2; their other editions are in the bucket alone. A release is public once its GitHub release is, so upload to a draft's tag first.

`script/release_files.py` does the uploads, and the release scripts below call it. It checks each file's MD5 against the bucket's and puts the feeds up last:

```bash
script/release_files.py upload v0.6.2-48 FILE…   # to the bucket, then the installers to the GitHub release
script/release_files.py list v0.6.2-48           # what the bucket has
script/release_files.py prune                    # updates no feed offers any more; --delete removes them
```

It takes the bucket's key from `OPENARC_RELEASES_S3_KEY_ID` and `OPENARC_RELEASES_S3_SECRET`; `list` and `prune` without `--delete` need none. Run `prune --delete` after a stable release: it removes archives, deltas, feeds and `.zsync` files of older releases and keeps every installer.

## Editions

Every stable and beta release publishes four app editions, each bundling a different set of engines. WebKit is a system framework, so every edition includes it. Windows and Linux have the same editions with the system's own web view in WebKit's place ([below](#editions-on-windows-and-linux)); the rest of this part is the Mac's.

Each edition comes as two builds, for Apple silicon and for Intel ([Architectures](#architectures)): `<arch>` below is `arm64` or `x64`.

| Edition | Engines besides WebKit | Archives and disk images | Appcast asset |
| --- | --- | --- | --- |
| `chrome` | the Chrome engine | `OpenArc-Chrome-<version>-<build>-<arch>` | `appcast-chrome.xml`, and `appcast.xml` without deltas |
| `full` | the Chrome engine, Ladybird | `OpenArc-Full-<version>-<build>-<arch>` | `appcast-full.xml` |
| `ladybird` | Ladybird | `OpenArc-Ladybird-<version>-<build>-<arch>` | `appcast-ladybird.xml` |
| `webkit` | none | `OpenArc-WebKit-<version>-<build>-<arch>` | `appcast-webkit.xml` |

The Mac app runs on macOS 13 and later (`deploymentTarget` in `project.yml`, the Chrome engine's own minimum too). Ladybird needs macOS 14.4, which its build sets: on an older Mac the `full` edition runs without it (Settings leaves it out, as for a bundle without it), and the `ladybird` edition is not offered. `script/release_edition.sh` writes Ladybird's minimum into that edition's `LSMinimumSystemVersion`, so its appcast says so too (Sparkle's `generate_appcast` copies the key) and Sparkle skips it there; Settings ▸ General ▸ Edition lists only the editions this Mac runs (`core_edition_minimum_system_version`), and a saved choice it cannot run updates the installed edition instead.

Zipped without the GPUI shell and for Apple silicon alone, a dry run in December 2026 gave `chrome` 176 MB, `full` 256 MB, `ladybird` 112 MB and `webkit` 20 MB. Every edition also carries the GPUI shell (`Contents/Frameworks/libopenarc_desktop.dylib`, [gpui-shell.md](gpui-shell.md)), which draws the app's windows; it adds about 13 MB to each zip. The shell runs on the Chrome engine, and on WebKit in an edition without it.

`chrome` is the default edition: the website's download button uses its disk image for the visitor's Mac, and its appcast also goes up as the release's main `appcast.xml`. The other editions are behind Edition on the [download page](https://openarcbrowser.app/download/). The release index (`/v1/releases`) derives each asset's `edition` from its name: pre-edition releases published one full bundle as `OpenArc-<version>-<build>`, labeled `full`, and releases from before the Chrome engine replaced CEF also carry `OpenArc-CEF-…`, labeled `cef`.

`full` is the default for local builds, Debug builds, and `./build.sh build`. A bundle without the `OpenArcEdition` Info.plist key, or with a value the app does not know, is treated as `full`, whose feed installs a bundle with every engine. Install the Full zip on a development Mac.

`script/release_edition.sh APP EDITION` turns a copy of a full Release bundle into an edition. It removes the excluded engines (paths are defined in `script/bundle_engines.sh`, which `script/stage_engines.sh` also stages from; an edition without the Chrome engine also loses Chromium's credits) and writes the edition to Info.plist as `OpenArcEdition`. With `--arch arm64` or `--arch x86_64` it also cuts the copy down to that architecture. `script/create_sparkle_release.sh` builds all editions unless `--editions` restricts the list; a published release must include `chrome`. It aborts if the bundle is missing an engine an edition requires, or still carries CEF (`Chromium Embedded Framework.framework`, left by an old incremental build). `OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1` lets `full` build without Ladybird; `ladybird` still aborts, so omit it from `--editions` instead. No edition builds without the Chrome engine except `ladybird` and `webkit`.

Settings ▸ General ▸ Edition selects which edition updates install; it defaults to the installed bundle's edition, and a saved choice of `cef` reads as `chrome`. The app appends `edition=<name>` to its feed URL for every edition. The server returns that edition's appcast from the newest release in the channel that includes it: stable reads stable releases, and Beta reads the newest release of either kind. A channel without that edition yet receives an empty appcast; an unknown edition returns 400. When the chosen edition differs from the installed one, the app also appends `from=<installed edition>`. The server then omits deltas from the appcast (since they patch earlier builds of the chosen edition) and reverses the order of its builds ([Architectures](#architectures)), and the app's version comparator treats the chosen edition's build of the installed version as newer, so the switch happens on the next update check rather than waiting for the next release.

Each edition and architecture uses its own Sparkle directory, `.build/releases/sparkle-updates-<edition>-<arch>` (`SPARKLE_UPDATES_DIR` replaces the path before `-<edition>`), so its deltas are generated from its own earlier archives. The first release for an architecture copies the newest universal archives from `sparkle-updates-<edition>`, the directory of the releases through 0.6.0: they are what the people updating to it run. A release gets deltas from two published builds: the one before it, which the Beta channel runs, and the newest stable one before it (one delta when they are the same), so eight or sixteen for the four editions and two architectures. An app further behind downloads the full archive once. The directory keeps the archives of these builds and the rest move to its `old_updates`. Sparkle names deltas `OpenArc<build>-<old build>.delta` in every edition, and a release holds only one file of a name, so deltas are uploaded as `OpenArc-<Title>-<arch>-<build>-<old build>.delta` and the uploaded appcast links those names. Files in the Sparkle directory keep Sparkle's original names for the next `generate_appcast` run; the EdDSA signature covers the delta's bytes, not its filename. The appcast embeds the release notes, and their `.md` file is uploaded once, with `chrome`.

### Editions on Windows and Linux

The system's web view is WebView2 on Windows and WebKitGTK on Linux, so the edition without another engine goes by that name in files and in Settings; its id stays `webkit`.

| Edition | Engines besides the system's | Windows installer | Linux AppImage | .deb and .rpm |
| --- | --- | --- | --- | --- |
| `chrome` | the Chrome engine | `OpenArc-Windows-Chrome-…` | `OpenArc-Linux-Chrome-…` | `openarc` |
| `full` | the Chrome engine, Ladybird | `OpenArc-Windows-Full-…` | `OpenArc-Linux-Full-…` | `openarc-full` |
| `ladybird` | Ladybird | `OpenArc-Windows-Ladybird-…` | `OpenArc-Linux-Ladybird-…` | `openarc-ladybird` |
| `webkit` | none | `OpenArc-Windows-WebView2-…` | `OpenArc-Linux-WebKitGTK-…` | `openarc-webkitgtk` |

`chrome` is the default: the website offers its files first, apt and dnf install it as `openarc`, and the Microsoft Store carries it. The others come from Edition on the download page or from Settings ▸ General ▸ Edition. Windows on ARM has no Ladybird, so only `chrome` and `webkit`.

An installed app is the edition whose engines lie beside its program (`chrome-engine`, `ladybird`; `Desktop/openarc-update/src/edition.rs`), so nothing else records it. One feed per system lists every edition's files, each with its `edition`; the app takes the one Settings names, the installed one by default, and a changed choice installs from the release it already has. Builds up to 0.6.0 know no editions and install the feed's first file for their processor. The release scripts therefore list `full` first, so an app that came with Ladybird keeps it. The .deb and .rpm of those builds are `openarc`, which is the `chrome` edition now: `openarc-full` brings Ladybird back.
Arch, Nix and Flatpak package the `chrome` edition's .deb alone, so Settings has no Edition there.

### Moving from CEF

Releases before the Chrome engine replaced CEF also published a `cef` edition: CEF alone, the default, with `appcast.xml` as its appcast, its archives in `.build/releases/sparkle-updates`, and a feed URL without `edition`. Its full edition carried CEF next to the Chrome engine and Ladybird. Those apps update like this:

- A `cef` app, and any app from before editions, sends no `edition` (or `edition=cef`) and reads the newest `appcast.xml` in its channel. From the first release without CEF on, that is the `chrome` edition's appcast with its deltas taken out: they patch earlier `chrome` builds, not CEF ones, so these apps download the full `chrome` archive once and then update within `chrome` with deltas, since the new app names its edition. The `sparkle-updates` directory is no longer read; keep it until no install is older than the first release without CEF, then delete it.
- A `full` app reads `appcast-full.xml` and moves to the new `full` (the Chrome engine and Ladybird) with a delta from its own earlier archive, which removes CEF.
- A `chrome`, `ladybird` or `webkit` app keeps its edition and its deltas.
- An app that picked CEF as its engine starts on the Chrome engine after the update ([engine-switching.md](engine-switching.md)).
- The server needs no change for this: the current server already serves `appcast.xml` to a feed without an edition and `appcast-<edition>.xml` to the others. The new server also accepts `cef` in `edition` and `from`, and skips releases without the requested appcast instead of failing, so a release with only Windows or Linux files does not break Mac updates.

A bundle without the Chrome engine falls back to Ladybird if Ladybird's framework is present, and otherwise to WebKit ([chrome-engine.md](chrome-engine.md), [ladybird-engine.md](ladybird-engine.md), [webkit-engine.md](webkit-engine.md)).

## One-time setup

- A Developer ID Application certificate in the login keychain. Only the team's Account Holder can create one.
- Notarization credentials from an App Store Connect Team key with the Developer role. Store them with `xcrun notarytool store-credentials openarc-notary --key AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER`.
- The Sparkle EdDSA private key in the keychain under the account `OpenArc`. Its public key is `OPENARC_SPARKLE_PUBLIC_KEY` in `project.yml`.
- `gh`, signed in with access to the repository.
- The Chrome engine for the Mac, built on the Linux build host and pulled with `./script/chrome_engine.sh pull` ([chrome-engine.md](chrome-engine.md)), and Ladybird for the `full` and `ladybird` editions (`./script/ladybird_engine.sh pull`, [ladybird-engine.md](ladybird-engine.md)). No CEF build or CEF release is involved, so a release can follow a new stable Chromium on the day it ships.

## Release notes

Notes are written for people who use the app, and their span depends on the release kind:

- A pre-release covers the changes since the release just before it, stable or pre-release.
- A stable release covers everything since the previous stable release, since stable-channel users install it straight from that one. Merge the pre-releases' notes in between and add anything they missed; drop fixes for bugs that appeared after the previous stable release, and describe a feature reworked across pre-releases in its final form. The notes say what changed, not which release they are measured from: no "since 0.5.0" or "the previous stable release".

Promoting an already published pre-release to stable (`gh release edit TAG --prerelease=false`) keeps its pre-release notes, so rewrite them in the same step: the release body (`gh release edit TAG --notes-file`), the `.md` asset, and the `<description>` of every edition's appcast asset, which embed the notes (download them from the CDN, replace the CDATA text, upload with `script/release_files.py upload`). Also replace the edition copies of the `.md` in the local Sparkle directories, which `generate_appcast` reads again.

GitHub, the appcasts and the app have the notes in English. The website shows a stable release's notes in its visitor's language: before publishing one, or promoting a pre-release, save the English text as `Website/notes/TAG/en.md`, exactly as in the release body, and its translations beside it ([Languages](../Website/README.md#languages)). Notes edited later need the same edit in all of these files; until then the website shows them in English. A pre-release's notes are not translated.

## Local Full build on Apple silicon

Run `./build.sh local-release` when the app changes are ready for verification. It runs the Debug build
and tests while compiling the arm64 Release in a separate DerivedData directory. Both builds share one
generated Xcode project. Avoid starting another build in the same checkout until this command exits.

After both builds and the tests pass, the command checks the Full edition and signs it with Developer ID.
The result is `.build/local-release/OpenArc.app`. The app and GPUI library contain only arm64 code.
The prebuilt Chrome and Ladybird frameworks may also contain Intel code. The command leaves the installed
app alone and skips notarization and publication. Rebuild if the sources or engine exports change.

For distribution, use the publishing steps below, which start from a universal Release.

## Publishing

```bash
./script/create_sparkle_release.sh --repo levochkaa/OpenArc --notes notes.md
```

`--editions chrome,webkit` publishes only those editions; a published release must include `chrome`. Every release, `--prerelease` too, publishes all four by default.

The script:

1. Builds Release, or takes `--app`. `./build.sh build --release` builds the GPUI shell's library with `script/gpui_shell.sh build --release` (on the Linux build host when it answers, `OPENARC_GPUI_BUILD_HOST=local` on the Mac) and stages it stripped. The bundle must carry every engine the chosen editions ship: without the Chrome engine the script stops, and without Ladybird unless `OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1`. A bundle that still carries CEF stops it too, and so does one without the GPUI shell, which would not start.

Then, for each edition and architecture in `.build/releases/work/<tag>/<edition>/<arch>`, up to five at a time (`OPENARC_RELEASE_JOBS`):

2. Copies the bundle and turns the copy into the edition for that architecture with `script/release_edition.sh`.
3. Signs the copy with `script/sign_release_app.sh`: Developer ID, the hardened runtime, secure timestamps (the GPUI shell's library too), `Support/OpenArc-Distribution.entitlements` and the helper entitlements. Apple does not offer Sign in with Apple to Developer ID apps, so these builds leave it out. The script embeds a Developer ID provisioning profile for the app's bundle ID (`OPENARC_PROVISIONING_PROFILE`, or the first one found in `~/Library/MobileDevice/Provisioning Profiles` or Xcode's profiles) and adds the `<team>.<bundle ID>.webauthn` keychain group, which Touch ID passkeys need. Without a profile the group is left out, since macOS stops an app whose keychain group no profile allows, and passkeys fall back to a phone or a security key. Xcode makes the profile when it exports an archive with the `developer-id` method and automatic signing.
4. Notarizes and staples that copy.
5. Zips it into the Sparkle directory of that edition and architecture. Keep those directories between releases so later updates stay small.
6. Packs the same app into a disk image with `script/make_dmg.sh`: the app next to an `Applications` link, signed with the Developer ID, notarized and stapled. It is written to `.build/releases/work/<tag>`, outside the Sparkle directory, so updates keep using the zip while the website offers the disk image. For `chrome`, a third job makes a universal disk image the same way.

When all of them are ready:

7. Makes the deltas from the earlier archives with `script/make_deltas.py`, several at a time, six at most. A delta takes up to 7 GB, so another starts only while the Mac has that much unused and 6 GB more; with less they go one by one. `generate_appcast` makes them one after another, about four minutes each, so they are made here and it only signs them. Each delta is applied to its old app before it counts, and one that fails stops the release.
8. Generates each appcast, with the notes embedded and download links through `https://api.openarcbrowser.app/downloads/`. `generate_appcast` finds the deltas made and signs them.
9. Joins the edition's two appcasts into `appcast-<edition>.xml` with `script/merge_appcasts.py`, Apple silicon first. For `chrome`, also writes the main `appcast.xml`: its appcast without the `<sparkle:deltas>` blocks, for the apps from before the Chrome engine replaced CEF ([Moving from CEF](#moving-from-cef)). Sparkle signs each archive and delta, not the appcast, so the copy needs no signature of its own.
10. Last, uploads every edition's archives, disk images, appcast and deltas, the main `appcast.xml`, and the notes, to the bucket, and `chrome`'s disk images to the GitHub release, with `script/release_files.py`. A new release stays a draft until everything is up.
11. Then rebuilds the [release notes page](#release-notes-page) with the release and uploads it, when `OPENARC_WEBSITE_HOST` is set.

`--no-notarize` skips Developer ID signing and notarization, for local tests of the update flow: `script/release_edition.sh` signs each edition's app again with the identity the bundle had, and the disk image is unsigned. `--no-publish` uploads nothing. With `RELEASE_OUTPUT_DIR` and a throwaway key in `SPARKLE_ED_KEY_FILE`, a run writes nothing outside that directory and leaves the keychain's key alone:

```bash
RELEASE_OUTPUT_DIR=/tmp/openarc-release SPARKLE_ED_KEY_FILE=/tmp/ed_private.txt \
  ./script/create_sparkle_release.sh --app path/to/OpenArc.app --no-publish --no-notarize
```

### Release notes page

`https://openarcbrowser.app/releases` lists every stable release by platform (computers, iOS, Android), newest first: version, build, date, a Latest badge on each platform's newest one, and the notes. It opens at the visitor's platform; `#desktop`, `#ios` and `#android` lead to one. The computers' list narrows down to `#mac`, `#windows` or `#linux`: that leaves out releases without an installer for the system and the parts of the notes under a heading that names other systems alone ("Windows and Linux"), so keep such headings to the names. Pre-releases are on GitHub alone. Each version's newest build sits under the version's anchor (`#0.5.12`), every build under its own (`#0.5.12-29`); the App Store's versions have `ios-` in front (`#ios-0.6.0`), and a release for computers and Android at once is `#android-…` in the Android list. The app's "See what's new" card in the sidebar after an update, Help ▸ What's New in OpenArc and its command open the page at the running version (`whats_new` in the core); for a pre-release the page goes on to that release on GitHub.

`script/website.sh releases` builds `Website/` with the releases the server lists and the App Store's versions (`script/ios_releases.py`: dates from the public store page, builds and notes in every language from App Store Connect with the `OPENARC_ASC_*` key) built into `releases/index.html` and its translations (`ru/releases/index.html`) and uploads those pages and their assets to `/var/www/openarc.su` on `OPENARC_WEBSITE_HOST` (with `OPENARC_WEBSITE_SSH_KEY`); the rest of the site stays, so the landing page's card shows a new release's notes in English until the whole site is deployed. `create_sparkle_release.sh` runs it after publishing:

```bash
OPENARC_WEBSITE_HOST="$SERVICES_SSH_USER@$SERVICES_SSH_HOST" OPENARC_WEBSITE_SSH_KEY="$SERVICES_SSH_KEY" \
  ./script/create_sparkle_release.sh --repo levochkaa/OpenArc --notes notes.md
```

In the browser the page fetches `https://api.openarcbrowser.app/v1/releases?limit=100` again and adds releases published since its upload, so a release, a promotion to stable or edited notes show within the API's minute of caching even without the upload. A version the App Store releases after the upload comes from `/v1/releases/ios`, in English and without its build until the next one; Apple's lookup behind it can be a day late.

## Architectures

Every edition is published twice, for Apple silicon (`arm64`) and for Intel (`x64`), each about half the size of the universal builds that 0.5.12 to 0.6.0 were. Both are cut from one universal Release build: `script/release_edition.sh --arch` keeps one slice of every Mach-O file with `lipo` and drops the Chrome engine's V8 snapshot for the other processor, and the result is signed again. `python3 script/test_mac_release.py` tests the cutting and the joining of the appcasts.

The `chrome` edition also gets a universal disk image, `OpenArc-Chrome-<version>-<build>.dmg`, for a visitor whose browser does not tell the processor, and for setting up several Macs. It has no archive and no appcast item: the first update moves the app to its Mac's own build, downloaded in full.

An edition's appcast holds one item for each build, both with the same version:

- The Apple silicon item comes first and carries `sparkle:hardwareRequirements` arm64, which `generate_appcast` writes for a bundle without an Intel slice. Sparkle passes over it on an Intel Mac and otherwise takes the first of equal versions. So universal builds and an Intel build running under Rosetta move to the Apple silicon build with an ordinary update.
- While the app moves to another edition, its version comparator calls equal versions ascending, and Sparkle takes the last item, the Intel build, on every Mac. For a feed with `from=<installed edition>` the server therefore reverses the items (`with_items_reversed` in `Backend/src/updates.rs`). Deploy that server before the first release with two builds.
- The website and the Homebrew cask pick the disk image by the ending of its name. A browser rarely tells the processor: the website asks Chromium for it, and elsewhere looks for the texture formats only Apple's own GPUs have. Without either answer it offers the universal disk image.

A Mac Release build includes arm64 and x86_64 slices for the app, helpers, GPUI, and bundled engines. Debug defaults to the current Mac. `OPENARC_MAC_ARCHS` selects the GPUI slices. `OPENARC_CHROME_ENGINE_ARCHS=universal` and `OPENARC_LADYBIRD_ARCHS=universal` require both engine builds at pull time. See [chromium-build.md](chromium-build.md#universal-framework) and [ladybird-engine.md](ladybird-engine.md). Before signing, `script/create_sparkle_release.sh` checks the bundle with `openarc_check_architectures`. `OPENARC_RELEASE_ARCHS=arm64` builds the Apple silicon half alone, for a local test with arm64 engines; a published release needs both.

## Windows

The Windows app is the GPUI shell ([gpui-shell.md](gpui-shell.md)) on the Chrome engine, Ladybird
([ladybird-engine.md](ladybird-engine.md#windows)) or WebView2, shipped as a per-user installer for each processor and
[edition](#editions-on-windows-and-linux): `OpenArc-Windows-<edition>-<version>-<build>-x64-setup.exe` and, for Windows
on ARM, `…-arm64-setup.exe`, uploaded to the same release as the Mac's archives, with the update feed
`desktop-windows.json` beside them. The same run makes the [Microsoft Store](#microsoft-store)'s package. Version and build number are the Mac's (`MARKETING_VERSION`,
`CURRENT_PROJECT_VERSION`).

```bash
./script/release_windows.sh --notes notes.md --upload v0.5.10-27 --repo levochkaa/OpenArc
```

Without `--upload` the installers and feed stay in `.build/releases/windows/<version>-<build>`. `--arch x64` or
`--arch arm64` builds only that one, `--edition` only that edition (both repeatable), and `--formats exe` leaves the
Store's package out. The script, for each processor:

1. Has GPUI's Direct3D shaders compiled: an optimized Windows build embeds them, and `fxc.exe` runs only on Windows,
   so `script/windows/gpui_shaders.ps1` runs on a Windows machine with the Windows SDK (`OPENARC_WINDOWS_HOST`,
   default `win`) once per version of the shaders; the `.cso` files stay on the build host with their digest
   (`GPUI_SHADERS_DIR` gives a folder of them instead).
2. Builds the optimized program and the shell's library and lays them out on the Linux build host
   (`script/gpui_shell.sh windows-package` with `OPENARC_WINDOWS_ARCH`): `openarc.exe`, the Chrome engine in
   `chrome-engine\` (`~/chrome-engine-win/artifacts/dist`, or `~/chrome-engine-win-arm64/artifacts/dist` for arm64,
   with the library as `openarc_chrome_shell.dll`) and, on x64, Ladybird in `ladybird\`; it stops without the Chrome
   engine. GPUI's compiled shaders serve both processors. No CEF release takes part, so a Chrome stable ships the day it is built. The
   executable carries the app icon (`Desktop/openarc-desktop/windows/openarc.ico`) and its version; `openarc --version`
   prints it. `chromium-version` beside it, which About reads, is the engine's `.chromium-version` (else the
   checkout's `Chromium/VERSION`).
   Each executable needs the app-local Visual C++ runtime on a clean Windows installation. The layout step
   copies the release DLLs from the Microsoft toolchain installed by `win-toolchain` into the app root,
   `chrome-engine` and, when shipped, `ladybird/bin`. The x64 hosts also need `vcruntime140_1.dll` and
   Ladybird needs `msvcp140.dll`. The release script checks PE32+ headers and architecture before signing.
3. Signs every program and library without a signature with Authenticode, when a certificate is given (below).
4. Writes an installer for each edition, from the layout without the engines it leaves out, with NSIS
   (`script/windows/installer.nsi`; `makensis` from Debian's package, unpacked into `~/openarc-desktop/tools` on the
   build host without root), and signs it and its uninstaller. NSIS compresses on one core, up to ten minutes for an
   edition, so the installers and the Store's package are packed side by side while the next processor's build goes
   on; signing takes one at a time. Their output comes once all are done.
5. Packs the `chrome` edition for the Microsoft Store (below), then deletes the layout.
6. Writes `desktop-windows.json` with `openarc-update-tool` (`Desktop/openarc-update`): the version, build, notes,
   and each installer (`arch` `x86_64` or `aarch64`) with its size, SHA-256 and Ed25519 signature with the release key, the same key Sparkle signs the
   Mac's archives with (`SPARKLE_ED_KEY_FILE`, `SPARKLE_ED_PRIVATE_KEY`, or the keychain's, exported for the run).
   The download link goes through the server's `/downloads/` proxy.

### The installer

NSIS builds on Linux without Wine and installs per user without administrator rights, as Chrome does: into
`%LOCALAPPDATA%\Programs\OpenArc`, with an entry in Apps ▸ Installed apps (`HKCU\…\Uninstall\OpenArc`), a Start
shortcut, and the registration Default Apps reads: `Software\Clients\StartMenuInternet\OpenArc` with its
capabilities (http, https, `.htm`, `.html`, `.shtml`, `.xht`, `.xhtml`, `.svg`, `.webp`, `.pdf`), the `OpenArcHTML`
class that opens them (`openarc.exe "%1"`), `RegisteredApplications`, Open with, and App Paths. Windows lets only the
person pick the default browser: Set as Default Browser opens Settings ▸ Apps ▸ Default apps at OpenArc's page.
The Microsoft Store's package is an MSIX ([below](#microsoft-store)); outside the Store Windows installs one only with
a trusted signature, and it has no editions to switch between. WiX's Linux port (`wixl`) builds per-user MSIs but lacks the custom
actions an update needs.

Each processor has its own installer (`-DARCH=x64|arm64`), so neither download carries the other's engine. Both are
x64 NSIS programs, which Windows 11 on ARM runs; the arm64 one stops on a PC that is not ARM64. Windows 10 on ARM,
which runs no x64 programs, is not supported. The x64 build also runs on ARM under Windows' emulation and keeps
updating to x64.

The installer lists what it installs in `installed-files.txt`; the next version's installer and the uninstaller
delete exactly those files, so nothing else in the folder is touched. An update runs the new installer silently in
place (`/S /UPDATE`), which waits for the app to quit and keeps the folder, Start shortcut and profile
(`%LOCALAPPDATA%\OpenArc`). The uninstaller keeps the profile unless the person asks to delete it.

While the installer waits for the app's files and replaces them it holds the mutex `Local\<app id>-Install`. An
`openarc.exe` started meanwhile, with no OpenArc running to take its links, would run a program half old and half
new and keep files open that are about to be written: it writes its arguments to
`%LOCALAPPDATA%\<app id>\launch-after-install.txt` and ends (`openarc_update::launch_after_install`), and a silent
installer starts the app with them when it is done. Without such a launch, Restart and Update's installer starts
the app itself, with `--after-update`: where the person already started the app again, that launch opens no second
window (`instance.rs`). An installer that gives up after a minute of busy files (another copy still runs, such as
a site installed as an app) replaces nothing and starts the app the same way.

The update switches in `relaunch.txt` are UTF-8 without a BOM, including when Windows uses
a legacy code page. A manual launch during setup takes precedence. Its separate
`launch-after-install.txt` uses UTF-16LE. If the executable path and switches together exceed
the NSIS string limit, setup starts the app without the extra switches. This keeps a truncated
path or runtime suffix out of the new process.

`--app-id ID --app-name NAME` builds a copy that lives beside a real install: its own folder, profile
(`%LOCALAPPDATA%\<ID>`), registry entries and Start shortcut. Checks use it with a throwaway key:

```bash
tool=Desktop/target/release/openarc-update-tool   # cargo build --release -p openarc-update --bin openarc-update-tool
$tool keygen --out /tmp/test.key > /tmp/test.pub
OPENARC_UPDATE_PUBLIC_KEY=$(cat /tmp/test.pub) SPARKLE_ED_KEY_FILE=/tmp/test.key \
  ./script/release_windows.sh --build 9001 --app-id OpenArcInstallTest --app-name "OpenArc Install Test" \
  --base-url http://127.0.0.1:47741 --out /tmp/win-9001
```

### Updates

The app reads `https://api.openarcbrowser.app/v1/desktop/windows/<channel>.json` (the newest release in the channel with a
`desktop-windows.json`, served by `Backend`) at launch and every six hours while Automatic Updates is on, downloads
the installer for its own processor into `%LOCALAPPDATA%\OpenArc\Updates`, and checks its size, SHA-256 and signature against the key the
build trusts (`OPENARC_SPARKLE_PUBLIC_KEY` in `project.yml`). Then the update toast offers Restart and Update; the app
also installs it when it quits, and while the computer is idle (the screen saver runs or Windows reports the
current session locked) with nothing playing, quitting without Warn Before Quitting's question and starting the new build. Settings ▸ General shows Automatic Updates and the channel, and
the [edition](#editions-on-windows-and-linux), as on the Mac. A build run from where it was built (`script/gpui_shell.sh windows-build`) has no updater.
`OPENARC_UPDATE_FEED_URL` (with `{os}` and `{channel}`) points an app at a test server.

### Code signing

Windows warns about an unsigned installer (SmartScreen: "Windows protected your PC") and an unsigned app. Builds are
unsigned until a certificate is given. Since 2023 a code-signing key must live in a hardware module or a cloud
service, so a `.pfx` file works only for test certificates; the release goes through a signing service:

- **Azure Trusted Signing** (Microsoft's; about USD 10 a month at its launch, for validated organizations and, in
  some countries, individuals): sign with `jsign` on the build host, which runs on Linux:
  `OPENARC_WINDOWS_SIGN_COMMAND='jsign --storetype TRUSTEDSIGNING --keystore weu.codesigning.azure.net --storepass "$(az account get-access-token --resource https://codesigning.azure.net --query accessToken -o tsv)" --alias <account>/<profile> --tsaurl http://timestamp.acs.microsoft.com'`.
- **Certum Open Source Code Signing in the Cloud** with a WSL build host. Install [SimplySign Desktop](https://support.certum.eu/en/cert-offer-software-and-libraries/)
  and the Windows SDK signing tools on Windows. Connect SimplySign Desktop as the Windows user who runs WSL.
  Run `script/release_windows.sh --certum` on the Mac. Before building, the script requires one current Certum
  code signing certificate in that user's personal store. It pins the thumbprint for the whole run. The Windows
  SDK's SignTool signs through SimplySign with SHA-256 and an RFC 3161 timestamp. Verification runs on Windows
  before each signed file replaces its unsigned copy. If the session expires, reconnect and run the release again.
- **An OV or EV certificate in a cloud HSM** (SSL.com eSigner, DigiCert KeyLocker, about USD
  200–500 a year): their PKCS#11 module with `osslsigncode -pkcs11module`, in `OPENARC_WINDOWS_SIGN_COMMAND`.

`OPENARC_WINDOWS_SIGN_COMMAND` runs on the build host with each file's path last. `OPENARC_WINDOWS_SIGN_PKCS12`
and `OPENARC_WINDOWS_SIGN_PASSWORD` sign with a `.pfx` through `osslsigncode` instead. Every `.exe` and `.dll`
without a signature is signed, then the installer and the uninstaller as NSIS writes them; timestamps come from
`OPENARC_WINDOWS_TIMESTAMP_URL` (default DigiCert's). A new certificate starts without SmartScreen reputation, which
grows with downloads; Trusted Signing and EV certificates start with more.

### Microsoft Store

Partner Center holds an individual developer account (publisher display name "Lev Poznyakov", seller ID 98010830)
with the name OpenArc reserved on 2026-12-12 as an MSIX app, Store ID `9PJ5NL6V4GZB`. A reserved name lapses unless
a submission follows within three months. The product identity an MSIX package declares in `AppxManifest.xml`
(`Package/Identity/Name`, `Package/Identity/Publisher`, `Package/Properties/PublisherDisplayName`) is in
`script/windows/msstore.env`, which the release script sources. The Store signs the MSIX packages it distributes, so a
Store build needs no certificate of ours.

`script/release_windows.sh` packs the `chrome` edition for both processors into
`OpenArc-Windows-Store-<version>-<build>.msixbundle` (`--formats msix` makes nothing else), which is uploaded to
Partner Center by hand and nowhere else. The Store takes browsers built on Chromium or Gecko alone, at most two major
versions behind, so its package has no Ladybird. `script/windows/msix.sh` fills in
`script/windows/AppxManifest.xml`, draws the icons in the sizes Windows asks for, and runs `makepri` and `makeappx`
from the Windows SDK on the build host's Windows. A Store version cannot start with 0 and must end with `.0`: 0.6.0 (40)
is `1.6.40.0`, the major version plus one, the minor version and the build number.

The app knows it runs from the package by its identity (`Desktop/openarc-native/src/store_package.rs`):

- The Store installs updates. Settings shows no update rows, and Check for Updates… opens OpenArc's page in the Store.
- The profile is `%LOCALAPPDATA%\Packages\<package family>\LocalCache\OpenArc`, apart from an installed copy's.
  The config folder (themes, plugins, userscripts) and Chat's folder are in the same `LocalCache\OpenArc`: what a package
  writes to `%APPDATA%` goes to a private copy that Explorer and editors never see. Windows deletes all of it with the
  app.
- The manifest registers the links and files the installer's registry keys do, and `mailto`. Set as Default Browser
  opens OpenArc's page in Default apps by its AppUserModelID.
- The program's folder changes with every update. Shortcuts, the jump list and relaunches start the package's
  execution alias, which is also `openarc` in a terminal.
- A Start menu shortcut written from a package stays invisible to Windows, so installed sites get theirs on the
  desktop, and their windows share OpenArc's taskbar button.

To test a package without a certificate, turn on Developer Mode, unpack the `.msix` with `makeappx unpack` and
register it with `Add-AppxPackage -Register AppxManifest.xml`.

#### Store listing

The listing is in every language of the interface: `script/msstore/listings/<language>.json` holds each one's
description, short description, features, search terms, license line and screenshot captions. Keep the languages in step
with `en-US.json`; `python3 script/msstore/check.py` compares them and checks the Store's length limits. The search terms
name no other browser or company, and the Store rejects a description that does. They say nothing about the price either,
"free browser" included, in any language (policy 10.1.3); `check.py` looks for such words.

Screenshots are 2880×1620 PNGs, five a language, in the App Store set's look. Take the captures from a copy of the
Windows app with a demo profile of public sites, in the light appearance, once for each interface language (App Language
takes effect in a new process): `spaces`, `split`, `command` (the command bar over a page), `work` and `blocker` (the site
controls open). Crop the window's border away and put them in `raw/<language>/windows/<name>.png`. Then, from the
repository root:

```sh
source script/xcode_env.sh
mkdir -p .build/appstore .build/msstore
xcrun swiftc -swift-version 6 -O script/appstore/compose.swift \
  Sources/Browser/BrowserImageThumbnailer.swift -o .build/appstore/compose
python3 script/msstore/listings.py captions .build/msstore/captions.json
.build/appstore/compose .build/msstore/captions.json raw .build/msstore/OpenArcStore en-US de ja
python3 script/msstore/listings.py import export.csv .build/msstore/OpenArcStore
```

`export.csv` is what Export listings gives in the submission, and `OpenArcStore` also needs the art every language shares:
`poster.png` (1440×2160), `box.png` (2160×2160) and `hero.png` (1920×1080 or 3840×2160). Import listings ▸ Upload folder
takes the finished folder and replaces the listing of every language in it. Import about five languages at a time, each batch
a folder with its languages' columns of `listings.csv` and their images, and wait for one to finish before the next: all 50 at
once, 250 images, stalled the import, and Partner Center then answered Access Denied for ten minutes.

To replace a package of the same version in a draft, remove it and save Packages first, then upload the new one. Uploaded
beside the removed one it fails on the equal full name, and the page keeps showing Analyzing package.

Submission options asks why the package needs `runFullTrust`, in at most 500 characters: a Win32 browser starts its
engine's processes and sandboxes them itself, saves to folders the person picks, and uses DPAPI and Credential Manager.

Submissions go through the Store submission API with a Microsoft Entra application of the account: `MSSTORE_TENANT_ID`,
`MSSTORE_CLIENT_ID`, `MSSTORE_CLIENT_SECRET` and `MSSTORE_SELLER_ID` in the maintainer's environment. Microsoft's
Store Developer CLI ([msstore-cli](https://github.com/microsoft/msstore-cli)) takes them through
`msstore reconfigure --tenantId … --sellerId … --clientId … --clientSecret …`; then `msstore apps list` lists the
account's apps and `msstore publish` submits a package. The API needs a Microsoft Entra tenant associated with the
account (Account settings ▸ Tenants) and only updates an app whose first submission went through Partner Center.

## Linux

The Linux app is the GPUI shell ([gpui-shell.md](gpui-shell.md)) on the Chrome engine, Ladybird
([ladybird-engine.md](ladybird-engine.md#linux)) or WebKitGTK, in the four
[editions](#editions-on-windows-and-linux), built on the Linux build host (Ubuntu 22.04, so glibc 2.35 or newer)
and shipped three ways, uploaded to the same release as the Mac's archives with the update feed
`desktop-linux.json` beside them:

| File | Installs to | Updates |
| --- | --- | --- |
| `OpenArc-Linux-<edition>-<version>-<build>-x86_64.AppImage` (and its `.zsync`) | wherever it is saved; runs without installing | replaces itself |
| `openarc_<version>.<build>-1_amd64.deb` | `/opt/openarc`, `openarc` on the PATH | apt, from the package repository |
| `openarc-<version>.<build>-1.x86_64.rpm` | the same | dnf, from the package repository |

The packages of the other editions are `openarc-full`, `openarc-ladybird` and `openarc-webkitgtk`. All of them install
to `/opt/openarc`, so only one can be there: `apt install openarc-full` takes the installed one's place, and dnf needs
`dnf install --allowerasing openarc-full`. The profile stays.

Each of them also runs without a display, as `openarc serve` ([headless.md](headless.md)). That mode needs Xvfb,
which no package depends on: a desktop install has no use for it.

Version and build number are the Mac's (`MARKETING_VERSION`, `CURRENT_PROJECT_VERSION`, compiled in by
`Desktop/openarc-update`); the packages' version is `<version>.<build>`, so dpkg and rpm order builds as Sparkle does.

```bash
OPENARC_REPO_HOST=user@server ./script/release_linux.sh --notes notes.md --key-file ed_private.txt \
  --publish v0.5.10-27
```

On a Mac the script copies the checkout's files to the build host (`OPENARC_DESKTOP_HOST`, default `wsl`, into
`~/openarc-release`) and runs there; it also runs on Linux directly. Its steps, each callable alone
(`build`, `stage`, `package`, `feed`, and `repo`, which `--publish` adds):

1. **build**: the program (`openarc`) and the shell's library the Chrome engine loads, in one release build without
   debug information, in `script/gpui_shell.sh`'s Cargo target folder. No CEF release takes part.
2. **stage**: `stage/openarc` with the program, the Chrome engine in `chrome-engine/`
   (`~/chrome-engine-linux/artifacts/dist`, with the library as `libopenarc_chrome_shell.so`), Ladybird in `ladybird/`
   (`~/ladybird-linux/dist`), the blocker's lists, `Credits.html`, `LICENSE`, `version` and `chromium-version` (About
   reads them; the engine's `.chromium-version`, else the checkout's `Chromium/VERSION`), icons in the
   hicolor sizes 16–512, `openarc.desktop` (Web Browser, `MimeType` for http, https, `openarc:`, `text/html` and
   XHTML, `StartupWMClass=openarc`, New Window and New Incognito Window actions) and AppStream metadata. Every ELF
   file is stripped.
3. **package** (`--formats appimage,deb,rpm`, `--editions chrome,full,ladybird,webkit`), for each edition, without the
   engines it leaves out: the AppImage from AppImage's type 2 runtime (the pinned `20251108`
   release) and a zstd SquashFS written by `script/release_linux/pack_appimage.py`, with update information
   `zsync|https://api.openarcbrowser.app/v1/desktop/linux/<channel>/OpenArc-<edition>-x86_64.AppImage.zsync` (`--channel`, stable by
   default; images from before editions name none and go on with `full`), and the `.zsync` from `zsyncmake`; the .deb and .rpm with nfpm (pinned, downloaded into
   `~/openarc-release/tools`). Their dependencies come from the libraries the ELF files load and do not carry
   (`depends.py`: the build host's packages for the .deb, sonames for the .rpm; a library one engine carries does not
   count for another), plus EGL, which GPUI opens itself;
   Mesa's EGL, GL and Vulkan drivers, GTK (Chrome's dialogs) and `xdg-utils` are recommended and WebKitGTK suggested
   (`openarc-webkitgtk` depends on it).
4. **feed**: `desktop-linux.json` with `openarc-update-tool`, listing every package with its size, SHA-256 and
   Ed25519 signature by the release key (the Sparkle key; export it with Sparkle's `generate_keys -x FILE` for
   `--key-file`, or set `OPENARC_UPDATE_KEY_FILE` or `OPENARC_UPDATE_PRIVATE_KEY`), linked through the server's
   `/downloads/` proxy (`--download-base`).

5. **repo**: the apt and dnf repositories' metadata for the .deb and .rpm, signed with the repository key (below), in
   `repo/` of the output; uploaded to the server after the release's files (`--no-upload` keeps it local).

Output goes to `~/openarc-release/out/<version>-<build>` on the build host; `--publish TAG` copies it to
`.build/releases/linux/<version>-<build>` and uploads it to the release, the feed last, then the repositories.

### Sandboxes

The Chrome engine sandboxes its renderers with unprivileged user namespaces, or with its setuid helper where the kernel
does not allow them:

- The .deb and .rpm install `chrome-engine/chrome-sandbox` setuid root, and on AppArmor 4 (Ubuntu 23.10 and later,
  which allows user namespaces only to programs with a profile) the postinst installs and loads
  `/etc/apparmor.d/openarc` (`script/release_linux/apparmor-openarc`), which removal takes away again.
- An AppImage cannot carry a setuid file (its mount is `nosuid`), so it ships without the helper. Its `AppRun` tries a
  user namespace; where none is allowed it sets `OPENARC_CHROME_NO_SANDBOX=1` and the shell starts Chrome with
  `--no-sandbox`, logging it. The .deb is the sandboxed choice on such systems.

### Desktop integration

The packages put `openarc.desktop`, the icons and the metadata in `/usr/share` and run `update-desktop-database` and
`gtk-update-icon-cache`; an AppImage carries them inside, which AppImage launchers (Gear Lever, AppImageLauncher)
install. Set as Default Browser writes `~/.local/share/applications/openarc.desktop` (pointing at `$APPIMAGE` or the
program, with the icons copied to `~/.local/share/icons`) unless a package's desktop file starts this program, then
runs `xdg-settings set default-web-browser openarc.desktop` and, where that is missing or did not take, writes the
http, https, HTML and XHTML defaults to `~/.config/mimeapps.list` itself (`default_browser_linux.rs`). A second
`openarc` on the same profile (a link from another app, the desktop file's actions) hands its links to the running
shell over `instance.sock` in the profile and ends (`instance.rs`). The windows' X11 class is `openarc`.

The profile is `~/.local/share/openarc` (`$XDG_DATA_HOME/openarc`). No package touches it: upgrades and removal keep
it.

### Updates

As on Windows, the app reads `https://api.openarcbrowser.app/v1/desktop/linux/<channel>.json` at launch and every six hours
while Automatic Updates is on. What it does depends on how it was installed (`install-kind` beside the program, or
`$APPIMAGE`):

- **AppImage** in a folder the person can write: downloads the new AppImage into `~/.local/share/openarc/Updates`,
  checks its size, SHA-256 and signature, and offers Restart and Update; at quit it copies the image beside the
  running one and renames it over it (`Desktop/openarc-update/src/linux.rs`), so the file is whole at every moment
  and the running process keeps its open copy. Restart and Update starts the new image once the old process has
  ended, with `--after-update`, so an image the person started meanwhile opens no second window; while the computer is idle (GNOME's or the freedesktop screen saver is active, or logind marks the session
  locked) and nothing plays, the app does the same on its own. The `.zsync` lets AppImageUpdate and other tools update it too, downloading only the changed blocks.
- **.deb, .rpm**, or an AppImage in a folder it cannot write: the toast says a new version is out and opens the
  download page; for a package, apt or dnf installs it from the package repository (below) with the system's other
  updates. With another edition chosen in Settings, the toast downloads that edition's file instead.
- **Arch, Nix, Flatpak** ([Package managers](#package-managers)): the same toast, from the first release after 0.6.0;
  0.6.0 has no updater there.
- A build run from where it was built (`script/gpui_shell.sh linux-build`) has no updater.

### Package repositories

The .deb and .rpm add OpenArc's apt or dnf repository, so the package manager updates them, as Chrome's packages do:

| | apt | dnf |
| --- | --- | --- |
| Repository | `https://api.openarcbrowser.app/linux/apt`, suites `stable` and `beta`, component `main` | `https://api.openarcbrowser.app/linux/rpm/stable` (or `beta`) |
| File the postinst writes | `/etc/apt/sources.list.d/openarc.list` | `/etc/yum.repos.d/openarc.repo` |
| Key, a file of the package | `/usr/share/keyrings/openarc.gpg` (`signed-by`) | `/etc/pki/rpm-gpg/RPM-GPG-KEY-openarc` (`repo_gpgcheck=1`) |

The postinst writes the file at every install and upgrade, with `stable`; a file of its own keeps the channel someone
put in it (`beta`) and, for dnf, `enabled`; one without its first line (`# Written by the openarc package`), or whose
`deb` line is commented out, stays as it is. Removal (not an upgrade or another edition in its place) deletes it. The packages carry no signature of
their own (dnf's `gpgcheck=0`): the signed metadata lists each one's SHA-256. Plain `rpm -i` on Fedora 45 (rpm 6)
refuses an unsigned package; `dnf install ./openarc-….rpm` takes it.

The .rpm has epoch 1 (`1:<version>.<build>-1`): Fedora ships an unrelated `openarc` (the ARC mail milter, `0:1.3.2`),
which dnf would otherwise install over OpenArc as a newer version. Debian and Ubuntu have no such package.

The server keeps only the metadata, in `/var/www/openarc-packages` (served as `/linux/` by Caddy's `api.openarcbrowser.app`
block): `apt/dists/<suite>/{InRelease,Release,Release.gpg,main/binary-amd64/Packages*}`,
`rpm/<suite>/repodata/` with `repomd.xml.asc`, and the key as `openarc.asc`. The metadata names the packages
`apt/pool/<file>` and `rpm/<suite>/packages/<file>`, which Caddy redirects (302) to `/downloads/<file>`, the
release's asset; apt and dnf follow redirects. Each channel holds one build, the newest: the `repo` step writes the
release's channel (`stable` and `beta` for a stable release, `beta` for a beta) and replaces only those folders. It
writes apt's metadata with `apt-ftparchive` and dnf's with `createrepo_c` (gzip, read by dnf and zypper of every age;
from Fedora's package in a Docker image of its own, `openarc-createrepo`, where the build host lacks it). It stops
when the output has no package, since empty repositories take every update away (`OPENARC_REPO_EMPTY=1` writes them
anyway, as for the first setup).

The repository key ("OpenArc Packages", ed25519, no passphrase, no expiry, fingerprint
`906056ABFA78268681E880CA6D7D7233AB5E351E`) is not the release key: its public half is
`script/release_linux/openarc-packages.asc`, which the packages carry and the step checks the signing key against;
the secret half is in `~/.config/openarc-release/gnupg` on the build host (`OPENARC_REPO_GNUPGHOME`), with a backup
and the revocation certificate outside the repository. A new key has to reach installs in a package from metadata
still signed with the old one before the metadata changes key.

Without a package (or for a check), the repository is added by hand, with the key in `/etc/apt/keyrings` so the
package's own copy does not replace it; the postinst leaves such a file alone:

```bash
sudo install -d /etc/apt/keyrings
curl -fsSL https://api.openarcbrowser.app/linux/openarc.asc | sudo gpg --dearmor -o /etc/apt/keyrings/openarc.gpg
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/openarc.gpg] https://api.openarcbrowser.app/linux/apt stable main" |
  sudo tee /etc/apt/sources.list.d/openarc.list
sudo apt update && sudo apt install openarc
```

### Checking updates

`OPENARC_UPDATE_FEED_URL` points an app at a test feed. The update flow can be checked end to end with a throwaway
key and two builds, as on Windows:

```bash
tool=Desktop/target/release/openarc-update-tool   # on the build host: cargo build --release -p openarc-update --bin openarc-update-tool
$tool keygen --out /tmp/test.key > /tmp/test.pub
./script/release_linux.sh build stage package --build 9001 --public-key "$(cat /tmp/test.pub)" --formats appimage
./script/release_linux.sh --build 9002 --public-key "$(cat /tmp/test.pub)" --formats appimage --key-file /tmp/test.key \
  --download-base http://127.0.0.1:47795/0.5.10-9002
# serve ~/openarc-release/out on 47795, then run build 9001's AppImage with
# OPENARC_UPDATE_FEED_URL=http://127.0.0.1:47795/0.5.10-9002/desktop-linux.json and a HOME of its own.
```

### Not done yet

- Signing: the packages are not GPG-signed (`dpkg-sig`, `rpm --addsign`; the repositories' signed metadata stands in
  for it) and the AppImage carries no embedded signature; the feed's Ed25519 signatures are what the updater checks.
- zypper: the .rpm writes no `/etc/zypp/repos.d` file, though the dnf repository serves zypper as it is.
- arm64 builds and Snap.

## Android

The Android app takes its version from `openarc.versionName` and `openarc.versionCode` in `Android/gradle.properties`:
the same version and build number as `project.yml`. Android installs an APK over another only when its build number is
not lower.

```bash
OPENARC_CHROME_ENGINE_TARGET=android ./script/chrome_engine.sh app
script/android_sign.sh --compress Android/app-chromium/build/OpenArc.apk OpenArc-Android-0.6.2-42-arm64.apk
gh release create v0.6.2-42 --repo levochkaa/OpenArc --verify-tag --draft --prerelease \
  --title "OpenArc 0.6.2 (42)" --notes-file notes.md
script/release_files.py upload v0.6.2-42 OpenArc-Android-0.6.2-42-arm64.apk
gh release edit v0.6.2-42 --repo levochkaa/OpenArc --draft=false
```

The release may carry the APK alone: each update feed reads the newest release that has its own platform's file, so
desktop apps on the Beta channel stay on theirs. The Android app offers the next APK by itself from build 43 on
([Updates](android-app.md#updates)); people install it over an older one by hand. The website offers the newest stable APK by its name, `OpenArc-Android-*-arm64.apk`, so keep that form. [android-app.md](android-app.md#signing) covers the key.

A stable release with the APK alone must not become GitHub's latest: `package_managers.py` and the website's fallback
links look there for the installers. Publish it with `--latest=false`, or promote a pre-release, with its
[notes](#release-notes) rewritten:

```bash
gh release edit v0.6.3-49 --repo levochkaa/OpenArc --prerelease=false --latest=false --notes-file Website/notes/v0.6.3-49/en.md
```

## Package managers

Homebrew, the AUR, Nix and Flatpak install a stable release's own files: none of them builds the app. Their files are
in `Packaging` and name one release by version, build and SHA-256.

| | A person runs | Made from | Published by |
| --- | --- | --- | --- |
| Homebrew (macOS) | `brew install levochkaa/tap/openarc` | the `chrome` edition's disk images | a push to `levochkaa/homebrew-tap` |
| Arch, Omarchy | `curl -fLO https://openarcbrowser.app/PKGBUILD && makepkg -si` | the .deb | a push of `main` here |
| The AUR, once we have an account | `yay -S openarc-browser-bin` | the .deb | a push to the AUR |
| Nix | `nix run github:levochkaa/OpenArc` | the .deb | a push of `main` here |
| Flatpak | `flatpak install https://api.openarcbrowser.app/linux/flatpak/openarc.flatpakref` | the .deb | an upload to our server |

After a stable release is on GitHub with its Mac and Linux files:

```bash
script/package_managers.py update            # fill the files in from the newest stable release
git commit -m "tech(release): package OpenArc <version>" Packaging   # then push main: Nix and Arch read it
OPENARC_REPO_HOST=user@server script/package_managers.py publish     # homebrew, aur and flatpak, or the ones named
```

`update` reads the checksums GitHub keeps for the release's assets, refuses a pre-release, and writes
`Packaging/arch/.SRCINFO` from the PKGBUILD as `makepkg --printsrcinfo` would. `check` says whether the files agree.
`publish` refuses uncommitted changes. `python3 script/test_package_managers.py` tests the script without the network.

The first publication also needs:

- **Homebrew:** `gh` signed in as the owner. The script creates the `homebrew-tap` repository.
- **AUR:** an account at `aur.archlinux.org` with this computer's SSH key. The first push creates the package. New
  registrations were closed on 2026-12-23, so the website gives the command that builds from the PKGBUILD in this
  repository, to which the server redirects `/PKGBUILD`. After the first push put `yay -S openarc-browser-bin` in
  `Website/src/download/PackageManagers.tsx`. Until then name what to publish: `publish homebrew flatpak`.
- **Flatpak:** the repository key on the build host and access to the server, which `release_linux.sh` uses too.

All three Linux packages write `install-kind` (`pacman`, `nix`, `flatpak`), so the app leaves its files to the package
manager and only says that a new version is out. The profile stays where the .deb keeps it, except in the Flatpak
(`~/.var/app/su.openarc.OpenArc/data/openarc`).

### Homebrew

The cask has `auto_updates true`: the app updates itself through Sparkle, and `brew upgrade` skips it unless asked with
`--greedy`. `update` writes the cask's address and checksums for both processors; 0.6.0 and earlier have no such files.
The cask links the app's `openarc` command into Homebrew's `bin`; the app's own link, `~/.local/bin/openarc`, is a
different file. `brew uninstall` keeps the profile and `brew uninstall --zap` moves it to the Trash.

Check a change with `brew style` and `brew audit --cask --strict` in a tap of a separate Homebrew prefix, and install
with `--appdir` into a temporary folder. Give that Homebrew a `HOME` of its own: it writes to `~/.homebrew`.

### Arch

`openarc` in the AUR is an unrelated mail milter that also installs `/usr/bin/openarc`, so the package is
`openarc-browser-bin` and conflicts with it. It unpacks the .deb without the apt key and the AppArmor profile, and keeps
`chrome-sandbox` setuid root. When `depends.py` finds a new library for the .rpm, add its Arch package to `depends`
and run `package_managers.py update`, which also rewrites `.SRCINFO`; raise `pkgrel` for a change within one release.

### Nix

`flake.nix` offers `packages.x86_64-linux.default`, `overlays.default` (`pkgs.openarc-browser`) and a check;
`Packaging/nix/package.nix` patches the .deb's programs for the Nix store. `withWebKitGTK = true` adds the system web
view. The flake reads nothing of the repository but `Packaging/nix`, though `github:` downloads the whole source
archive.

The Nix store holds no setuid file, so Chrome's sandbox needs unprivileged user namespaces. NixOS allows them. Ubuntu
23.10 and later do not without an AppArmor profile. The package carries one (`Packaging/nix/apparmor-openarc`), and the
shell shows the command that installs it instead of starting Chrome (`sandbox.rs`; [nix.md](nix.md)). Outside NixOS the
package draws with nixpkgs' Mesa.

`nix flake check` builds the package, `nix fmt` formats the files and `nix flake update` moves nixpkgs.

### Flatpak

The Flatpak (`su.openarc.OpenArc`) comes from a repository of our own, not a single-file bundle: `flatpak update` and
software centers update an app from a repository, and never a bundle's. It is small (5 MB): it holds the launcher,
the desktop files and Zypak, and names the .deb as extra data, which each computer downloads from GitHub, checks and
unpacks. The runtime comes from Flathub. Flathub itself would be a separate submission, reviewed there.

`publish flatpak` runs `script/release_linux/flatpak_repo.sh` on the build host, with `flatpak-builder` or, without it,
in a Fedora container, signs the repository with the package repositories' key ([above](#package-repositories)) and
uploads it to `/var/www/openarc-packages/flatpak`. `package_managers.py flatpak` only builds it, into
`.build/releases/flatpak`. The release scripts replace only `apt` and `rpm` in that folder.

Chrome's own sandbox needs user namespaces, which Flatpak forbids. Zypak starts the renderers in Flatpak sandboxes of
their own instead; it wraps Chrome alone (`chrome.sh`), as it unloads itself from any other program.

What the Flatpak does not do:

- It cannot make itself the default browser; the desktop's settings can. From the first release after 0.6.0 the app does
  not offer it there.
- It reads files outside Downloads only through the file chooser, but for the other browsers' data (below).
- `openarc serve` does not run ([headless.md](headless.md)).

Importing reads the other browsers' folders in the home, which the manifest opens read-only: a browser added to
`linux_data_directory` (the core's `import/sources.rs`) needs its folder there too, and its Flatpak's
(`~/.var/app/<id>`) and snap's (`~/snap/<name>`), which the import finds as well. Passwords and cookies sealed
with a key in the keyring, and Firefox's folder in `~/.config` (new installs since Firefox 147), come over from the
first release after 0.6.0. The sandbox keeps OpenArc's own saved passwords in a file sealed through the desktop's
Secret portal, which GNOME Keyring and KWallet provide; on a desktop without one they are not kept.

A person who does not want OpenArc to see the other browsers closes a folder with, for example,
`flatpak override --user --nofilesystem=xdg-config/google-chrome su.openarc.OpenArc`.

## Counting downloads

Copies in use are counted by the apps' [usage marks](usage-marks.md). Downloads are not: GitHub counts only what people
take from GitHub, and the CDN counts nothing for us. So the server counts its own redirects: `openarc-usage.timer` runs `script/usage_counts.py count` every hour over Caddy's
access log and keeps the totals of each UTC day by platform in `/var/lib/openarc-usage/daily.csv`.

```bash
OPENARC_REPO_HOST=user@server script/usage_counts.py report    # the table; --csv as it is stored
OPENARC_REPO_HOST=user@server script/usage_counts.py install   # after a change of the script or its units
```

Each kind has the day's different addresses and its requests:

- `site`: a browser took an installer from the website. Robots, checksums and command-line clients are left out.
- `update`: the app fetched an update, on the Mac also a delta.
- `check`: the app asked for a newer version: Android at most every 6 hours, Windows and Linux at launch and every
  6 hours, the Mac every hour. Mobile networks give one phone several addresses a day, so on Android it is well above
  the number of devices.
- `package`: apt, dnf or Flatpak read our Linux repositories. Those copies do not ask the feed.

iPhone and iPad are in App Store Connect, and downloads from GitHub (Homebrew, Nix and the AUR too) in its
`download_count`. A day is `open` until it ends, and `partial` when the counter began in its middle or the log dropped
lines before a run read them.

No address is stored. To count an address once a day, the state holds a hash of it with a random key of that day; the
key and the hashes are deleted when the day is over. The access log itself is Caddy's and keeps addresses until it rolls.
`python3 script/test_usage_counts.py` tests the script without the server.
