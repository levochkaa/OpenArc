---
name: engine-update
description: Move OpenArc to a new release of an engine it depends on - Chromium (the Chrome engine; the automation builds it for mac (arm64 and x86_64), linux and win (x64 and arm64) on the Linux build host), Ladybird (built on the Mac) or pi (the chat's agent, downloaded by the app) - port OpenArc's changes, fix pipeline, build and API breaks, verify, publish a Beta and report to the owner. Use when a thread says a Chromium, Ladybird or pi update started or is ready, or when asked to update Chromium, Chrome, Ladybird or pi.
---

# Engine update

The automation found a new upstream release and opened this thread in a worktree of its own, based on `main`: on `tech/chromium-<version>` for Chromium, on `tech/weekly-<date>` for the week's other updates (`docs/weekly-updates.md`). When the first message names Ladybird and pi, do step 1 for each and steps 2 to 7 once for both: one Beta, one message. You own the update from there to a Beta release and a Telegram message to the owner. The stable channel waits for the owner's OK.

| Engine | Automation | Engine part |
| --- | --- | --- |
| Chromium | `docs/chromium-updates.md`: a watcher on the Linux build host builds the Chrome engine for a new Chrome stable; the Mac's `mac-tick` opened this thread and sends the pipeline's milestones as `[chromium-watch]` messages. | [chromium.md](chromium.md) |
| Ladybird | `docs/ladybird-updates.md`: the Mac's weekly run saw a new Ladybird release tag and opened this thread; you build it on the Mac. | [ladybird.md](ladybird.md) |
| pi | `docs/pi-updates.md`: the Mac's weekly run saw a new pi release and opened this thread; nothing is built, the app downloads the release it pins. | [pi.md](pi.md) |

Read the engine part now. Its steps bring the new engine to this worktree; this file has the steps every engine shares.

Rules:

- Read first: the engine's automation doc, `docs/releasing.md`, `docs/smoke-test.md`, `AGENTS.md`, and `LOCAL.md` in the main checkout when it exists (`$(git rev-parse --git-common-dir)/../LOCAL.md`); its rules apply to every file, commit and release text you write.
- Run every command from this worktree.
- Wait for long builds inside the turn (a background command, then `t3_background_wait` or an `until` loop), not by ending the turn.
- Keep every OpenArc behavior. Port each OpenArc change to the new upstream code, not to the old lines. Drop one only when upstream now does the same thing, and say so in the commit message.
- If a system dialog blocks the update or a check, identify the app and read the prompt. When the task doesn't need what it asks for, click Cancel yourself and retry the blocked step immediately. Don't wait for the owner or send a Telegram alert. This includes Windows Firewall prompts for VcXsrv and isolated test builds, even if Windows remembers the denial. Leave unrelated dialogs alone.
- Telegram is for the owner's attention only: the Mac already sent "started" with this thread's link. Send `notify` once at the end (step 7) and otherwise only when you are blocked on something only the owner can do or decide.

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

## 4. Version, credits and docs

- Version text: the engine part lists the files; `git grep` the old version strings to find them all. Refresh the engine's license text in `Sources/Browser/Resources/Credits.html` if upstream changed it.
- Build number: Sparkle compares `CURRENT_PROJECT_VERSION`. Set it in `project.yml` to one more than the highest of `main`'s value and every published release's build (`gh release list --repo levochkaa/OpenArc --limit 20`; tags read `v<version>-<build>`). Keep `MARKETING_VERSION` unless its version already has a stable release (a GitHub release that is not a pre-release, or the iOS version released on the App Store); then raise it once, as `docs/releasing.md` describes. Another engine's update may publish in the meantime: check again right before step 5.

## 5. Push main, then build and publish the Beta

Focused commits, for example `tech(chromium): move to chromium 160.0.8195.19`, `tech(ladybird): move to ladybird 2026.48.1` or `tech(chat): move pi to 1.11.0`, and `fix(<engine>): ...` for each API fix that needs its own explanation. Follow AGENTS.md's commit rules and attribution, and check the staged diff and message against LOCAL.md's grep before each commit.

A Beta request from the owner or either watcher authorizes landing and pushing the release changes, including the version bump. Local verification alone stops at a local commit. Repeat this step for every release fix and rebuild.

Write release notes for people who use the app. Cover the engine version, what it brings (Chromium security fixes, notable Ladybird changes, or what the chat gains from pi, such as new models) and visible changes. Set `notes` to the notes file. Run both blocks in the same Bash session.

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
git -C "$MAIN" push origin "$release_sha:refs/heads/main"
test "$(git ls-remote --exit-code origin refs/heads/main | cut -f1)" = "$release_sha"
./build.sh build --release
test "$(git rev-parse HEAD)" = "$release_sha"
app="$PWD/.build/xcode/Build/Products/Release/OpenArc.app"
version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
build="$(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist")"
tag="v$version-$build"
git push origin "$release_sha:refs/tags/$tag"
SPARKLE_UPDATES_DIR="$MAIN/.build/releases/sparkle-updates" \
  ./script/create_sparkle_release.sh --repo levochkaa/OpenArc --prerelease --app "$app" --tag "$tag" --notes "$notes"
```

`SPARKLE_UPDATES_DIR` keeps the earlier archives for deltas. Never omit `--prerelease` or overwrite an existing tag.

## 6. Hand over the engine

After the Beta is published, follow the engine part's handover instructions to share the new engine and release the watcher's hold with its `done` command.

## 7. Tell the owner, then stop

```bash
script/chromium_watch.sh notify "<message>"     # or script/ladybird_watch.py or script/pi_watch.py notify; all send the same way
```

This is the "finished" message; the owner gets no other one from the update unless you are blocked. Write it in the owner's language from the thread's instructions. Include: the old and new engine versions, the release tag and that it is on Beta only, which OpenArc changes needed porting by hand and what changed in them, the API fixes, the smoke test's WARN/SKIP lines, and what to check by hand: the engine part's list plus each behavior you ported by hand, named concretely.

Ask the owner to reply OK to promote this Beta to stable. Stop until they approve that release.

## Promote to stable (only after the owner's OK)

Promote the approved tag in place. The release commit is already on `main`.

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
