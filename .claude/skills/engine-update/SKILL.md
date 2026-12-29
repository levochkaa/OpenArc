---
name: engine-update
description: Move OpenArc to a new release of an engine it depends on - Chromium (the Chrome engine; the automation builds it for mac (arm64 and x86_64), linux and win (x64 and arm64) on the Linux build host), Ladybird (built on the Mac) or pi (the chat's agent, downloaded by the app) - port OpenArc's changes, fix pipeline, build and API breaks, verify, publish a Beta for the Mac, Windows and Linux, with a new Chromium for Android too, and report to the owner. Use when a thread says a Chromium, Ladybird or pi update started or is ready, or when asked to update Chromium, Chrome, Ladybird or pi.
---

# Engine update

The automation found a new upstream release and opened this thread in a worktree of its own, based on `main`: on `tech/chromium-<version>` for Chromium, on `tech/weekly-<date>` for the week's other updates (`docs/weekly-updates.md`). The week's updates, Ladybird, pi and GPUI, share the thread and the Beta: do step 1 for each and steps 2 to 7 once for all. You own the update from there to a Beta release and a Telegram message to the owner. The stable channel waits for the owner's OK.

| Engine | Automation | Engine part |
| --- | --- | --- |
| Chromium | `docs/chromium-updates.md`: a watcher on the Linux build host builds the Chrome engine for a new Chrome stable; the Mac's `mac-tick` opened this thread and sends the pipeline's milestones as `[chromium-watch]` messages. | [chromium.md](chromium.md) |
| Ladybird | `docs/ladybird-updates.md`: the Mac's weekly run saw a new Ladybird release tag and opened this thread; you build it on the Mac. | [ladybird.md](ladybird.md) |
| pi | `docs/pi-updates.md`: the Mac's weekly run saw a new pi release and opened this thread; nothing is built, the app downloads the release it pins. | [pi.md](pi.md) |
| GPUI | `docs/gpui-updates.md`: the Mac's weekly run saw a newer GPUI in Zed's stable release and prepared a commit for it; you port OpenArc's patches onto it. | the `gpui-update` skill, its steps 1 to 6 |

Read the engine part now. Its steps bring the new engine to this worktree; this file has the steps every engine shares.

Rules:

- Read first: the engine's automation doc, `docs/releasing.md`, `docs/smoke-test.md`, `AGENTS.md`, and `LOCAL.md` in the main checkout when it exists (`$(git rev-parse --git-common-dir)/../LOCAL.md`); its rules apply to every file, commit and release text you write.
- Run every command from this worktree.
- Wait for long builds inside the turn (a background command, then `t3_background_wait` or an `until` loop), not by ending the turn.
- Keep every OpenArc behavior. Port each OpenArc change to the new upstream code, not to the old lines. Drop one only when upstream now does the same thing, and say so in the commit message.
- If a system dialog blocks the update or a check, identify the app and read the prompt. When the task doesn't need what it asks for, click Cancel yourself and retry the blocked step immediately. Don't wait for the owner or send a Telegram alert. This includes Windows Firewall prompts for VcXsrv and isolated test builds, even if Windows remembers the denial. Leave unrelated dialogs alone.
- Telegram is for the owner's attention only: the Mac already sent "started" with this thread's link. Send `notify` once to ask for the SimplySign code (step 5), once at the end (step 7), and otherwise only when you are blocked on something only the owner can do or decide.

## 1. Engine steps

Do the engine part's steps until it says to come back here. The app then builds against the new engine from this worktree; other checkouts keep the old one until step 6.

## 2. Build and test the app

```bash
./build.sh build
./build.sh test
./build.sh ios-build     # the iOS app shares the sync core; it must still build
```

Fix every error and every warning in OpenArc's code; a warning-free build is the bar. Run SwiftFormat with the repository `.swiftformat` on each Swift file you changed.

## 3. Smoke test

Run the engine part's smoke tests. Every FAIL is yours to fix before a release. Keep each WARN and SKIP with its reason for the message in step 7. Never launch or touch the owner's running OpenArc; live checks use an isolated copy (`docs/smoke-test.md`).

Then play the engine part's live checks and each behavior you ported by hand yourself, in an isolated copy, before step 5; fix what they find. A check that needs a release file (a Developer ID build, a signed APK) waits for that file: play it before the draft goes public. Leave the owner only Touch ID, their own sign-ins and macOS permission prompts.

## 4. Version, credits and docs

- Version text: the engine part lists the files; `git grep` the old version strings to find them all. Refresh the engine's license text in `Sources/Browser/Resources/Credits.html` if upstream changed it.
- Build number: Sparkle compares `CURRENT_PROJECT_VERSION`. Set it in `project.yml` to one more than the highest of `main`'s value and every published release's build (`gh release list --repo levochkaa/OpenArc --limit 20`; tags read `v<version>-<build>`). Keep `MARKETING_VERSION` unless its version already has a stable release (a GitHub release that is not a pre-release, or the iOS version released on the App Store); then raise it once, as `docs/releasing.md` describes. Another engine's update may publish in the meantime: check again right before step 5. With a new Chromium, set the same two numbers in `Android/gradle.properties` (`openarc.versionName`, `openarc.versionCode`); otherwise leave that file alone.

## 5. Push main, then build and publish the Beta

One GitHub release carries the Mac, Windows and Linux files of one commit, under one build number, and Android's when the update moves Chromium. Ladybird, pi and GPUI are not in the Android app, so a Beta with only those has no Android file. Each app's updater reads the newest release with its own platform's file, so a platform left out stays on the build before without a word. iOS is not part of it: it runs on the system's WebKit and ships through TestFlight.

Focused commits, for example `tech(chromium): move to chromium 160.0.8195.19`, `tech(ladybird): move to ladybird 2026.48.1`, `tech(chat): move pi to 1.11.0` or `tech(gpui): move to the gpui of zed v1.35.0`, and `fix(<engine>): ...` for each API fix that needs its own explanation. Follow AGENTS.md's commit rules and attribution, and check the staged diff and message against LOCAL.md's grep before each commit.

A Beta request from the owner or either watcher authorizes landing and pushing the release changes, including the version bump. It also authorizes publishing it: ask nobody before the draft goes public. Local verification alone stops at a local commit. Repeat this step for every release fix and rebuild.

Write release notes for people who use the app, with what concerns one system under a heading of that system's name (`docs/releasing.md`, Release notes). Cover the engine version, what it brings (Chromium security fixes, notable Ladybird changes, or what the chat gains from pi, such as new models) and visible changes. Set `notes` to the notes file. Run both blocks in the same Bash session.

From the update worktree, fetch and rebase on current `main`. Stop if the primary checkout has local edits, its `main` differs from `origin/main`, or the update includes unrelated commits. If rebasing changes the code or version, repeat the affected checks and confirm the build number is still free.

```bash
set -euo pipefail
MAIN="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
git fetch origin main
test "$(git -C "$MAIN" branch --show-current)" = main
base="$(git rev-parse origin/main)"
test "$(git rev-parse main)" = "$base"
git -C "$MAIN" diff --quiet HEAD
git rebase "$base"
```

Fast-forward the primary checkout and verify the remote commit before building. Keep the worktree's engine export for the build. Push the tag at that exact commit so a later push to `main` cannot change what the tag points to.

```bash
set -euo pipefail
: "${MAIN:?}" "${base:?}" "${notes:?}"
test -s "$notes"
test "$(git -C "$MAIN" branch --show-current)" = main
test "$(git rev-parse main)" = "$base"
git -C "$MAIN" diff --quiet HEAD
git diff --quiet HEAD
release_sha="$(git rev-parse HEAD)"
git -C "$MAIN" merge --ff-only "$release_sha"
test "$(git rev-parse main)" = "$release_sha"
git -C "$MAIN" push origin "${release_sha}:refs/heads/main"
test "$(git ls-remote --exit-code origin refs/heads/main | cut -f1)" = "$release_sha"
./build.sh build --release
test "$(git rev-parse HEAD)" = "$release_sha"
app="$PWD/.build/xcode/Build/Products/Release/OpenArc.app"
version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
build="$(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist")"
tag="v$version-$build"
git push origin "${release_sha}:refs/tags/$tag"
gh release create "$tag" --repo levochkaa/OpenArc --verify-tag --draft --prerelease \
  --title "OpenArc $version ($build)" --notes-file "$notes"
```

The release stays a draft until all its files are there: the feeds read published releases only. `script/release_files.py`, which the runs call, puts every file into the CDN's bucket and the Chrome edition's installers into the GitHub release too; it needs `OPENARC_RELEASES_S3_KEY_ID` and `OPENARC_RELEASES_S3_SECRET`. Fill it with the runs below, each in the background with a log. The Mac's takes one to two hours; give it the longest timeout. The Mac's runs beside the others. Windows, Linux and Android compile on the Linux build host, so run those one after another. All of them build from this worktree: change nothing in it meanwhile.

```bash
# Mac: every edition, for Apple silicon and Intel
SPARKLE_UPDATES_DIR="$MAIN/.build/releases/sparkle-updates" \
  ./script/create_sparkle_release.sh --repo levochkaa/OpenArc --prerelease --app "$app" --tag "$tag" --notes "$notes"

# Windows: x64 and arm64, without a signature, to see that it builds; nothing is uploaded
./script/release_windows.sh --formats exe --notes "$notes"

# Windows, once the SimplySign session is live: signed and uploaded
./script/release_windows.sh --certum --formats exe --notes "$notes" --upload "$tag" --repo levochkaa/OpenArc

# Linux: the steps are named to leave out `repo`, which must wait for the release to be public
./script/release_linux.sh build stage package feed --channel beta --notes "$notes" \
  --key-file ~/.config/openarc-release/sparkle-ed25519.key --publish "$tag"

# Android: only with a new Chromium
grep -qx "openarc.versionName=$version" Android/gradle.properties
grep -qx "openarc.versionCode=$build" Android/gradle.properties
apk="$PWD/.build/releases/OpenArc-Android-$version-$build-arm64.apk"
OPENARC_CHROME_ENGINE_TARGET=android ./script/chrome_engine.sh pull
OPENARC_CHROME_ENGINE_TARGET=android ./script/chrome_engine.sh app
script/android_sign.sh --compress Android/app-chromium/build/OpenArc.apk "$apk"
script/release_files.py upload "$tag" "$apk"
```

- `SPARKLE_UPDATES_DIR` keeps the Mac's earlier archives for deltas. Never omit `--prerelease` or overwrite an existing tag. A second run of the Mac's script deletes its work folder for the tag first.
- Windows goes out only signed, and never holds up the others. Signing needs a live SimplySign session on the laptop, which lasts about two hours. The owner gives only the code from their phone; the rest is yours.
  - Test the session by signing a throwaway writable file with `signtool` under a timeout: `--certum`'s own check passes with an expired session. "No certificates were found" or a hang means it has expired.
  - If it has expired, open SimplySign's sign-in window on the laptop yourself. When the signed build can start at once, ask only for the code: `request_secret` in this thread, with a timeout that does not hold up the other platforms, plus one `notify` with the thread's link. Enter it yourself, never print it, and test the session again.
  - The session is live before you publish: run the signed line and ship Windows with the rest.
  - No code by then: publish without the Windows files. The owner's message (step 7) says that Windows waits for the code. When the owner replies in this thread, ask for a fresh code and run "Windows after the others" below.
  - Keep SimplySign's window minimized during Windows checks: it covers the app.
- Android: install the signed APK on an emulator of your own (`docs/android-engine.md`, In the emulator), open a page and read the engine's version before you upload it.
- A platform whose build cannot be fixed does not hold the others for long: publish without its files, and say in the notes and in the owner's message that it stays on the build before. Never upload another build's files in their place.

Check the draft, publish it, and only then point apt and dnf at its packages. Set `windows=1` first when the signed Windows files are in, and `apk_name="OpenArc-Android-$version-$build-arm64.apk"` with a new Chromium, so the checks ask for them too:

```bash
set -euo pipefail
assets="$(script/release_files.py list "$tag")"
windows_files=()
[[ -z "${windows:-}" ]] || windows_files=(desktop-windows.json "OpenArc-Windows-Chrome-$version-$build-x64-setup.exe" \
  "OpenArc-Windows-Chrome-$version-$build-arm64-setup.exe")
for file in appcast.xml appcast-chrome.xml appcast-full.xml appcast-ladybird.xml appcast-webkit.xml \
  "OpenArc-Chrome-$version-$build-arm64.dmg" "OpenArc-Chrome-$version-$build-x64.dmg" \
  ${windows_files[@]+"${windows_files[@]}"} \
  desktop-linux.json "OpenArc-Linux-Chrome-$version-$build-x86_64.AppImage" "openarc_$version.$build-1_amd64.deb" \
  "openarc-$version.$build-1.x86_64.rpm" ${apk_name:+"$apk_name"}; do
  grep -qxF "$file" <<<"$assets" || { echo "missing: $file"; exit 1; }
done
gh release edit "$tag" --repo levochkaa/OpenArc --draft=false --prerelease
OPENARC_REPO_HOST="$SERVICES_SSH_USER@$SERVICES_SSH_HOST" OPENARC_REPO_SSH_KEY="$SERVICES_SSH_KEY" \
  ./script/release_linux.sh repo --channel beta
sleep 90   # the server keeps GitHub's answer for a minute
curl -fsS "https://api.openarcbrowser.app/appcast.xml?channel=beta" | grep -c "sparkle:version=\"$build\"\|<sparkle:version>$build<"
for os in ${windows:+windows} linux; do
  curl -fsS "https://api.openarcbrowser.app/v1/desktop/$os/beta.json" | jq -e --argjson build "$build" '.build == $build'
done
```

Windows after the others, once the owner has given the code. The release is public, so its Windows users get the update as soon as the feed is in it. Set `version`, `build`, `tag` and `notes` to that release's again:

```bash
set -euo pipefail
git diff --quiet HEAD
git switch --detach "$tag"      # the release's own commit; go back to the branch afterwards
./script/release_windows.sh --certum --formats exe --notes "$notes" --upload "$tag" --repo levochkaa/OpenArc
sleep 90
curl -fsS https://api.openarcbrowser.app/v1/desktop/windows/beta.json | jq -e --argjson build "$build" '.build == $build'
```

Then tell the owner in this thread that Windows is out. When a newer Beta is out by then, skip this: its own Windows files replace these.

## 6. Hand over the engine

After the Beta is published, follow the engine part's handover instructions to share the new engine and release the watcher's hold with its `done` command.

## 7. Tell the owner, then stop

```bash
script/chromium_watch.sh notify "<message>"     # or script/ladybird_watch.py or script/pi_watch.py notify; all send the same way
```

This is the "finished" message; besides the request for the SimplySign code, the owner gets no other one from the update unless you are blocked. Write it in the owner's language from the thread's instructions. Include: the old and new engine versions, the release tag, that it is on Beta only, and the platforms it is out on (with any left out, and Windows when it waits for the code), which OpenArc changes needed porting by hand and what changed in them, the API fixes, the smoke test's WARN/SKIP lines, the live checks you played and their results, and what stayed unchecked and why.

Ask the owner to reply OK to promote this Beta to stable. Stop until they approve that release.

## Promote to stable (only after the owner's OK)

Promote the approved tag in place. The release commit is already on `main`. `docs/releasing.md` has the rest of a stable release: the notes rewritten to cover everything since the previous stable one, their translations, the release notes page and the package managers. Before the promotion, from the release commit:

- Windows still not in the release: open the SimplySign session as in step 5, asking the owner only for the code, then run its "Windows after the others".
- Linux: run its line of step 5 again with `--channel stable`, since an AppImage carries its channel. After the promotion, the `repo` line with `--channel stable`, which writes both channels.

```bash
gh release edit <tag> --repo levochkaa/OpenArc --prerelease=false --latest
curl -s https://api.openarcbrowser.app/appcast.xml | grep -o 'sparkle:version="[0-9]*"'   # shows the new build
```

Then notify the owner that it is on stable.

## Roll back

- Shared engine: the engine part says how to swap the old export back.
- Code: `git revert` the update's commits on `main`.
- A Beta with a bad engine: publish a fixed build with a higher build number on Beta (roll forward; Sparkle never offers a lower build). Build it against the old engine when the new one cannot be fixed quickly, and tell the owner.
- An update you abandon: the engine part's `done --result abandoned --note "<why>"`, and tell the owner.
